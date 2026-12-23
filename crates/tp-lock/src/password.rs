//! Checks passwords with PAM, the library that also does it when you log in.

use std::ffi::{CStr, CString};
use std::path::Path;
use std::process::Command;
use std::thread;

use pam_client::{Context, ConversationHandler, ErrorCode, Flag};
use smithay_client_toolkit::reexports::calloop::channel::Sender;

/// The name of our file in `/etc/pam.d`.
const SERVICE: &str = "tuxplace";

pub enum Answer {
    Right,
    Wrong(String),
}

/// A password that gets overwritten when it's not needed anymore, so it doesn't stay in
/// memory for longer than it has to.
#[derive(Default)]
pub struct Secret(Vec<u8>);

impl Secret {
    pub fn push(&mut self, text: &str) {
        if self.0.len() + text.len() > self.0.capacity() {
            // Growing a list leaves the old copy behind, so I make a new one and wipe that.
            let mut bigger = Vec::with_capacity((self.0.capacity() * 2).max(256));
            bigger.extend_from_slice(&self.0);
            self.0.fill(0);
            self.0 = bigger;
        }
        self.0.extend_from_slice(text.as_bytes());
    }

    /// Removes the last letter. One letter can take up to four bytes.
    pub fn pop(&mut self) {
        while let Some(byte) = self.0.pop() {
            if byte & 0b1100_0000 != 0b1000_0000 {
                break;
            }
        }
    }

    pub fn letters(&self) -> usize {
        self.0
            .iter()
            .filter(|byte| **byte & 0b1100_0000 != 0b1000_0000)
            .count()
    }

    pub fn clear(&mut self) {
        self.0.fill(0);
        self.0.clear();
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.clear();
    }
}

struct Conversation {
    password: Secret,
    message: String,
}

impl ConversationHandler for Conversation {
    fn prompt_echo_on(&mut self, _: &CStr) -> Result<CString, ErrorCode> {
        Err(ErrorCode::CONV_ERR)
    }

    fn prompt_echo_off(&mut self, _: &CStr) -> Result<CString, ErrorCode> {
        CString::new(self.password.0.clone()).map_err(|_| ErrorCode::CONV_ERR)
    }

    fn text_info(&mut self, message: &CStr) {
        self.message = message.to_string_lossy().into_owned();
    }

    fn error_msg(&mut self, message: &CStr) {
        self.message = message.to_string_lossy().into_owned();
    }
}

/// Makes sure that checking a password can work at all, and says who's logged in.
pub fn ready() -> Result<String, String> {
    let folders = ["/etc/pam.d", "/usr/etc/pam.d", "/usr/lib/pam.d"];
    if !folders
        .iter()
        .any(|folder| Path::new(folder).join(SERVICE).is_file())
    {
        return Err(
            "I won't lock, because /etc/pam.d/tuxplace is missing and no password \
                    would work. `tp-ctl doctor` says more."
                .into(),
        );
    }
    // Variables like USER can say anything, so I ask the system who this really is.
    let output = Command::new("id")
        .arg("-un")
        .output()
        .map_err(|e| format!("id: {e}"))?;
    let user = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if user.is_empty() {
        return Err("I don't know who's logged in".into());
    }
    Ok(user)
}

fn check(user: &str, password: Secret) -> Result<(), String> {
    let conversation = Conversation {
        password,
        message: String::new(),
    };
    let mut context =
        Context::new(SERVICE, Some(user), conversation).map_err(|error| error.to_string())?;
    let result = context
        .authenticate(Flag::NONE)
        .and_then(|()| context.acct_mgmt(Flag::NONE));
    let code = match result {
        Ok(()) => return Ok(()),
        Err(error) => error.code(),
    };
    let message = std::mem::take(&mut context.conversation_mut().message);
    if !message.is_empty() {
        return Err(message);
    }
    Err(match code {
        ErrorCode::AUTH_ERR => tp_common::i18n::tr("That's not the right password."),
        other => format!("PAM: {other:?}"),
    })
}

/// PAM waits a bit after a wrong password, so this runs next to the drawing.
pub fn start(user: &str, password: Secret, answer: Sender<Answer>) {
    let user = user.to_owned();
    thread::spawn(move || {
        let result = match check(&user, password) {
            Ok(()) => Answer::Right,
            Err(error) => Answer::Wrong(error),
        };
        // If nobody listens, the program is ending anyway.
        let _ = answer.send(result);
    });
}

#[cfg(test)]
mod tests {
    use super::Secret;

    #[test]
    fn counts_and_removes_whole_letters() {
        let mut secret = Secret::default();
        secret.push("aé");
        secret.push("漢");
        assert_eq!(secret.letters(), 3);
        secret.pop();
        assert_eq!(secret.0, "aé".as_bytes());
        secret.pop();
        assert_eq!(secret.0, b"a");
        secret.pop();
        secret.pop();
        assert_eq!(secret.letters(), 0);
    }

    #[test]
    fn long_passwords_survive_growing() {
        let mut secret = Secret::default();
        for _ in 0..1000 {
            secret.push("x");
        }
        assert_eq!(secret.0, vec![b'x'; 1000]);
    }
}
