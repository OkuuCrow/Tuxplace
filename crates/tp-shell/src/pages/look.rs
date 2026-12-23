//! Look Era and the three palettes.

use std::rc::Rc;

use tp_common::i18n::tr;
use tp_common::skin::{Colors, Scheme};
use tp_common::{paths, Color, Config, Era};
use tp_notebook::{column, note};
use tp_ui::bus::{self, or_complain};
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gdk, gio, glib, pango};
use tp_ui::{carry, dialog, look, preview};

use super::{button, page, Pages};

pub fn era() -> Pages {
    vec![page("Era", "Pick a look", || {
        let content = column();
        content.append(&era_choice());
        content.append(&note(&tr("It changes right away. Your apps stay open.")));
        content.upcast()
    })]
}

/// A small picture of every era. Clicking one switches to it.
pub fn era_choice() -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    let current = Era::current();
    let mut first: Option<gtk::CheckButton> = None;
    for file in Era::all() {
        let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let picture = preview::era(&file);
        let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        frame.add_css_class("sunken");
        frame.append(&picture);
        let choice = gtk::CheckButton::with_label(&file.name);
        choice.set_group(first.as_ref());
        choice.set_active(file.number == current);
        first.get_or_insert_with(|| choice.clone());
        let number = file.number.0;
        choice.connect_toggled(move |choice| {
            if choice.is_active() {
                bus::session_control(move |session| session.set_era(number), or_complain);
            }
        });
        let click = gtk::GestureClick::new();
        let target = choice.clone();
        click.connect_released(move |_, _, _, _| target.set_active(true));
        frame.add_controller(click);
        let words = note(&file.summary);
        words.set_max_width_chars(26);
        card.append(&frame);
        card.append(&choice);
        card.append(&words);
        row.append(&card);
    }
    row
}

fn change(change: impl FnOnce(&mut Config)) {
    or_complain(Config::update(change));
}

fn flow() -> gtk::FlowBox {
    gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .column_spacing(6)
        .row_spacing(6)
        .max_children_per_line(8)
        .valign(gtk::Align::Start)
        .build()
}

/// Makes something draggable with the right mouse button, like everything else here. The
/// left one works too, because there's nothing to select.
fn draggable(widget: &impl IsA<gtk::Widget>, kind: &'static str, text: String, missed: fn(&str)) {
    for button in [gdk::BUTTON_PRIMARY, gdk::BUTTON_SECONDARY] {
        let source = gtk::DragSource::new();
        source.set_button(button);
        source.set_actions(gdk::DragAction::COPY);
        let value = text.clone();
        source.connect_prepare(move |_, _, _| Some(carry::text_provider(kind, &value)));
        let value = text.clone();
        source.connect_drag_cancel(move |_, _, _| {
            missed(&value);
            false
        });
        widget.add_controller(source);
    }
}

/// Schemes always color the whole desktop, no matter where they land.
pub fn use_scheme(id: &str) {
    change(|config| {
        config.look.scheme = id.to_owned();
        config.look.colors.clear();
    });
}

pub fn schemes() -> Pages {
    vec![
        page("Schemes", "Color schemes", || {
            let content = column();
            let flow = flow();
            fill_schemes(&flow);
            let again = flow.clone();
            content.append(&flow);
            content.append(&note(&tr(
                "Click a scheme to use it, or drag it onto the desktop or a folder.",
            )));
            content.append(&button("Save my colors as a scheme...", move || {
                let flow = again.clone();
                let question = tr("What's it called?");
                dialog::prompt(&tr("Save the colors"), &question, "", move |name| {
                    or_complain(save_scheme(name));
                    fill_schemes(&flow);
                });
            }));
            content.upcast()
        }),
        page("Colors", "Change single colors", || {
            let content = column();
            let grid = gtk::Grid::builder()
                .column_spacing(10)
                .row_spacing(4)
                .build();
            for (index, name) in Colors::NAMES.iter().enumerate() {
                let index = index as i32;
                let (column, row) = (index % 2 * 2, index / 2);
                let words = tr(&name.replace('_', " "));
                let label = gtk::Label::builder().label(&words).xalign(0.0).build();
                let picker = gtk::ColorDialogButton::new(Some(
                    gtk::ColorDialog::builder().with_alpha(false).build(),
                ));
                let color = look::current().skin.colors.get(name).unwrap_or_default();
                picker.set_rgba(&to_rgba(color));
                picker.update_property(&[gtk::accessible::Property::Label(&words)]);
                picker.connect_rgba_notify(move |picker| {
                    let color = from_rgba(&picker.rgba());
                    change(|config| {
                        config.look.colors.insert((*name).to_owned(), color);
                    });
                });
                grid.attach(&label, column, row, 1, 1);
                grid.attach(&picker, column + 1, row, 1, 1);
            }
            content.append(&grid);
            content.append(&button("Back to the scheme's colors", || {
                change(|config| config.look.colors.clear());
            }));
            content.upcast()
        }),
    ]
}

fn fill_schemes(flow: &gtk::FlowBox) {
    while let Some(old) = flow.first_child() {
        flow.remove(&old);
    }
    let add = |id: &str, name: &str, scheme: Option<&Scheme>| {
        let card = gtk::Box::new(gtk::Orientation::Vertical, 3);
        card.append(&preview::scheme(scheme));
        card.append(&gtk::Label::new(Some(name)));
        let button = gtk::Button::builder().child(&card).build();
        button.add_css_class("flat");
        let chosen = id.to_owned();
        button.connect_clicked(move |_| use_scheme(&chosen));
        draggable(&button, carry::SCHEME, id.to_owned(), |_| {});
        flow.append(&button);
    };
    add("", &tr("The era's own"), None);
    for scheme in Scheme::all() {
        add(&scheme.id, &tr(&scheme.name), Some(&scheme));
    }
}

fn save_scheme(name: &str) -> Result<(), String> {
    let id: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let colors = &look::current().skin.colors;
    let mut text = format!("name = {}\n\n[colors]\n", toml::Value::from(name));
    for key in Colors::NAMES {
        if let Some(color) = colors.get(key) {
            text.push_str(&format!("{key} = \"{color}\"\n"));
        }
    }
    let path = paths::user_data_dir()
        .join("schemes")
        .join(format!("{id}.toml"));
    paths::write_atomic(&path, text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
}

fn to_rgba(color: Color) -> gdk::RGBA {
    let part = |value: u8| f32::from(value) / 255.0;
    gdk::RGBA::new(part(color.r), part(color.g), part(color.b), 1.0)
}

fn from_rgba(color: &gdk::RGBA) -> Color {
    let part = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::new(part(color.red()), part(color.green()), part(color.blue()))
}

const PALETTE: [&str; 40] = [
    "#FFFFFF", "#E0E0E0", "#C0C0C0", "#808080", "#404040", "#000000", "#800000", "#FF0000",
    "#FF8080", "#FFC0C0", "#804000", "#FF8000", "#FFC080", "#808000", "#FFFF00", "#FFFFC0",
    "#408000", "#80FF00", "#C0FFC0", "#008000", "#00FF00", "#80FF80", "#008040", "#00AAAA",
    "#7FB5A8", "#008080", "#00FFFF", "#C0FFFF", "#0080C0", "#80C0FF", "#000080", "#0000FF",
    "#1A2A9F", "#8080FF", "#C0C0FF", "#400080", "#8000FF", "#800080", "#FF00FF", "#FFC0FF",
];

/// Title bars belong to the compositor, and normal dropping doesn't reach them. So when a
/// drop missed everything, I ask the compositor if there's a title bar below the pointer.
fn missed_color(color: &str) {
    let color = color.to_owned();
    bus::windows(
        move |wm| wm.drop_color(&color),
        |answer| {
            if let Err(error) = answer {
                tracing::debug!("the color went nowhere: {error}");
            }
        },
    );
}

fn missed_font(font: &str) {
    let font = font.to_owned();
    bus::windows(
        move |wm| wm.drop_font(&font),
        |answer| {
            if let Err(error) = answer {
                tracing::debug!("the font went nowhere: {error}");
            }
        },
    );
}

fn swatch(color: Color, edit: Option<Rc<dyn Fn()>>) -> gtk::Widget {
    let area = gtk::DrawingArea::builder()
        .content_width(34)
        .content_height(26)
        .build();
    area.set_draw_func(move |_, context, _, _| {
        let color = to_rgba(color);
        context.set_source_rgb(
            color.red().into(),
            color.green().into(),
            color.blue().into(),
        );
        let _ = context.paint();
    });
    let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    frame.add_css_class("sunken");
    frame.append(&area);
    frame.set_tooltip_text(Some(&color.to_string()));
    draggable(&frame, carry::COLOR, color.to_string(), missed_color);
    if let Some(edit) = edit {
        let click = gtk::GestureClick::new();
        click.connect_released(move |_, times, _, _| {
            if times == 2 {
                edit();
            }
        });
        frame.add_controller(click);
    }
    frame.upcast()
}

fn fill_own_colors(flow: &gtk::FlowBox) {
    while let Some(old) = flow.first_child() {
        flow.remove(&old);
    }
    for (index, color) in Config::load().look.palette.into_iter().enumerate() {
        let again = flow.clone();
        let edit: Rc<dyn Fn()> = Rc::new(move || {
            let again = again.clone();
            pick_color(color, move |color| {
                change(|config| {
                    if let Some(slot) = config.look.palette.get_mut(index) {
                        *slot = color;
                    }
                });
                fill_own_colors(&again);
            });
        });
        flow.append(&swatch(color, Some(edit)));
    }
}

fn pick_color(start: Color, then: impl FnOnce(Color) + 'static) {
    let picker = gtk::ColorDialog::builder().with_alpha(false).build();
    picker.choose_rgba(
        None::<&gtk::Window>,
        Some(&to_rgba(start)),
        gio::Cancellable::NONE,
        move |answer| {
            // An error here only means that someone pressed Cancel.
            if let Ok(color) = answer {
                then(from_rgba(&color));
            }
        },
    );
}

pub fn colors() -> Pages {
    vec![page("Palette", "Drag a color somewhere", || {
        let content = column();
        let all = flow();
        for color in PALETTE {
            if let Ok(color) = color.parse() {
                all.append(&swatch(color, None));
            }
        }
        content.append(&all);
        content.append(&super::heading("Your own colors"));
        let own = flow();
        fill_own_colors(&own);
        content.append(&own);
        content.append(&button("Add a color...", move || {
            let own = own.clone();
            pick_color(Color::WHITE, move |color| {
                change(|config| config.look.palette.push(color));
                fill_own_colors(&own);
            });
        }));
        content.append(&button("Title bars back to normal", || {
            change(|config| {
                config.windows.title_colors.clear();
                config.windows.title_fonts.clear();
            });
        }));
        content.append(&note(&tr(
            "Drop a color on the desktop, a folder, a title bar or the name below an icon. \
             Double-click your own colors to change them.",
        )));
        content.upcast()
    })]
}

fn usual_fonts() -> Vec<String> {
    let mut fonts: Vec<String> = ["Nimbus Sans 9", "Nimbus Sans Bold 9", "Liberation Sans 10"]
        .iter()
        .chain(&[
            "DejaVu Sans 9",
            "DejaVu Serif 10",
            "DejaVu Sans Mono 9",
            "Terminus 9",
        ])
        .map(|&font| font.to_owned())
        .collect();
    fonts.extend(Config::load().look.fonts);
    fonts
}

fn fill_fonts(list: &gtk::ListBox) {
    while let Some(old) = list.first_child() {
        list.remove(&old);
    }
    for font in usual_fonts() {
        let label = gtk::Label::builder().label(&font).xalign(0.0).build();
        let attributes = pango::AttrList::new();
        attributes.insert(pango::AttrFontDesc::new(
            &pango::FontDescription::from_string(&font),
        ));
        label.set_attributes(Some(&attributes));
        tp_ui::add_row(list, &label, &font);
        draggable(&label, carry::FONT, font, missed_font);
    }
}

pub fn fonts() -> Pages {
    vec![page("Fonts", "Drag a font somewhere", || {
        let content = column();
        let (scroller, list) = super::list();
        fill_fonts(&list);
        content.append(&scroller);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let again = list.clone();
        row.append(&button("Add a font...", move || {
            let again = again.clone();
            gtk::FontDialog::new().choose_font(
                None::<&gtk::Window>,
                None,
                gio::Cancellable::NONE,
                move |answer| {
                    if let Ok(font) = answer {
                        change(|config| config.look.fonts.push(font.to_string()));
                        fill_fonts(&again);
                    }
                },
            );
        }));
        row.append(&button("Use it everywhere", move || {
            let index = list.selected_row().map(|row| row.index() as usize);
            let Some(font) = index.and_then(|index| usual_fonts().get(index).cloned()) else {
                return;
            };
            let font = pango::FontDescription::from_string(&font);
            let family = font.family().map(glib::GString::into).unwrap_or_default();
            change(|config| {
                config.look.font = family;
                config.look.font_size = Some(font.size() as f32 / pango::SCALE as f32);
            });
        }));
        row.append(&button("Back to normal", || {
            change(|config| {
                config.look.font.clear();
                config.look.font_size = None;
            });
        }));
        content.append(&row);
        content.append(&note(&tr(
            "Drop a font on a folder, a title bar or the name below an icon.",
        )));
        content.upcast()
    })]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_colors_are_real_colors() {
        for color in PALETTE {
            assert_eq!(color.parse::<Color>().unwrap().to_string(), color);
        }
    }

    #[test]
    fn colors_survive_the_round_trip() {
        for color in [Color::BLACK, Color::WHITE, Color::new(26, 42, 159)] {
            assert_eq!(from_rgba(&to_rgba(color)), color);
        }
    }
}
