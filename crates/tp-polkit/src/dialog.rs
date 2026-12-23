//! The dialog itself.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use async_channel::Sender;
use tp_common::audio;
use tp_common::i18n::tr;
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, glib};

use crate::agent::{Error, Request};
use crate::helper::{self, Line};

/// After this many wrong passwords the task counts as not allowed.
const TRIES: u32 = 3;

struct Parts {
    window: gtk::Window,
    users: gtk::DropDown,
    question: gtk::Label,
    field: gtk::PasswordEntry,
    status: gtk::Label,
    /// Where the typed password goes. It's empty while the helper is busy.
    answers: RefCell<Option<Sender<String>>>,
    cancelled: Cell<bool>,
}

fn build(request: &Request, cancel: Sender<()>, restart: Sender<()>) -> Rc<Parts> {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let label = |text: &str| {
        gtk::Label::builder()
            .label(text)
            .xalign(0.0)
            .wrap(true)
            .max_width_chars(46)
            .build()
    };
    let message = label(&request.message);
    message.add_css_class("heading");
    let users: Vec<&str> = request.users.iter().map(String::as_str).collect();
    let users = gtk::DropDown::from_strings(&users);
    users.set_visible(request.users.len() > 1);
    let question = label(&tr("Password:"));
    let field = gtk::PasswordEntry::builder()
        .show_peek_icon(false)
        .activates_default(true)
        .hexpand(true)
        .build();
    let status = label("");
    let action = label(&tr("Action: %1").replace("%1", &request.action));
    action.add_css_class("dim-label");
    content.append(&message);
    content.append(&users);
    content.append(&question);
    content.append(&field);
    content.append(&status);
    content.append(&action);

    let icon = if request.icon.is_empty() {
        "dialog-password"
    } else {
        &request.icon
    };
    let shared: Rc<RefCell<Option<Rc<Parts>>>> = Rc::default();
    let parts = shared.clone();
    let window = tp_ui::dialog::build(
        &tr("Password needed"),
        icon,
        &content,
        &[&tr("OK"), &tr("Cancel")],
        move |_, button| {
            let parts = parts.borrow();
            let Some(parts) = parts.as_ref() else { return };
            if button == 0 {
                if let Some(answers) = parts.answers.take() {
                    let _ = answers.try_send(parts.field.text().into());
                    parts.field.set_text("");
                    parts.field.set_sensitive(false);
                    parts.status.set_label(&tr("Checking..."));
                }
            } else {
                parts.cancelled.set(true);
                let _ = cancel.try_send(());
            }
        },
    );
    users.connect_selected_notify(move |_| {
        let _ = restart.try_send(());
    });
    let parts = Rc::new(Parts {
        window,
        users,
        question,
        field,
        status,
        answers: RefCell::default(),
        cancelled: Cell::new(false),
    });
    shared.replace(Some(parts.clone()));
    let weak = Rc::downgrade(&shared);
    parts.window.connect_close_request(move |_| {
        // Closing the window means the same thing as Cancel.
        if let Some(parts) = weak.upgrade().and_then(|shared| shared.take()) {
            parts.cancelled.set(true);
            parts.answers.take();
        }
        glib::Propagation::Proceed
    });
    // The window owns this, and dropping the window drops it.
    let keep = shared;
    parts.window.connect_destroy(move |_| {
        keep.take();
    });
    parts
}

enum Next {
    Line(Option<Line>),
    Cancel,
    Restart,
}

/// Shows the dialog and waits until it's over.
pub async fn ask(request: Request) {
    let (cancel, cancelled) = async_channel::bounded(1);
    let (restart, restarted) = async_channel::unbounded();
    let parts = build(&request, cancel.clone(), restart);
    // polkit can call the whole thing off, and closing the window does too.
    let (from_polkit, to_dialog) = (request.cancelled.clone(), cancel.clone());
    glib::spawn_future_local(async move {
        if from_polkit.recv().await.is_ok() {
            let _ = to_dialog.try_send(());
        }
    });
    parts.window.connect_close_request(move |_| {
        let _ = cancel.try_send(());
        glib::Propagation::Proceed
    });
    audio::play("question");
    parts.window.present();

    let mut tries = 0;
    let result = 'tries: loop {
        let index = parts.users.selected() as usize;
        let user = request.users.get(index).unwrap_or(&request.users[0]);
        let (lines, answers) = helper::start(user, &request.cookie);
        loop {
            let next = first_of(&lines, &cancelled, &restarted).await;
            match next {
                Next::Cancel => {
                    break 'tries Err(Error::Cancelled("the user pressed Cancel".into()))
                }
                Next::Restart => continue 'tries,
                Next::Line(Some(Line::Question(text, _))) => {
                    parts.question.set_label(text.trim());
                    parts.field.set_sensitive(true);
                    parts.field.grab_focus();
                    parts.answers.replace(Some(answers.clone()));
                }
                Next::Line(Some(Line::Info(text) | Line::Problem(text))) => {
                    parts.status.set_label(text.trim());
                }
                Next::Line(Some(Line::Success)) => break 'tries Ok(()),
                Next::Line(Some(Line::Failure) | None) => {
                    tries += 1;
                    audio::play("error");
                    if tries >= TRIES {
                        break 'tries Err(Error::Failed("wrong password".into()));
                    }
                    parts
                        .status
                        .set_label(&tr("That didn't work. Please try again."));
                    continue 'tries;
                }
            }
        }
    };
    parts.answers.take();
    parts.window.destroy();
    // If polkit is gone, there's nobody left to tell.
    let _ = request.done.send(result).await;
}

/// Waits for whatever comes first.
async fn first_of(
    lines: &async_channel::Receiver<Line>,
    cancelled: &async_channel::Receiver<()>,
    restarted: &async_channel::Receiver<()>,
) -> Next {
    use std::future::Future;
    use std::pin::pin;
    use std::task::Poll;
    let mut line = pin!(lines.recv());
    let mut cancel = pin!(cancelled.recv());
    let mut restart = pin!(restarted.recv());
    std::future::poll_fn(move |context| {
        if cancel.as_mut().poll(context).is_ready() {
            Poll::Ready(Next::Cancel)
        } else if let Poll::Ready(Ok(())) = restart.as_mut().poll(context) {
            Poll::Ready(Next::Restart)
        } else if let Poll::Ready(line) = line.as_mut().poll(context) {
            Poll::Ready(Next::Line(line.ok()))
        } else {
            Poll::Pending
        }
    })
    .await
}
