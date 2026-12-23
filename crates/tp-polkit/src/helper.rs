//! polkit's own helper program checks the password, because that needs admin rights and we
//! don't have any. I only carry questions and answers between it and the dialog.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;

use async_channel::{Receiver, Sender};

/// Newer versions of polkit listen here, so the helper doesn't need special rights.
const SOCKET: &str = "/run/polkit/agent-helper.socket";
/// Every distro puts the helper somewhere else.
const PLACES: [&str; 5] = [
    "/usr/lib/polkit-1/polkit-agent-helper-1",
    "/usr/libexec/polkit-1/polkit-agent-helper-1",
    "/usr/libexec/polkit-agent-helper-1",
    "/usr/lib/policykit-1/polkit-agent-helper-1",
    "/usr/lib64/polkit-1/polkit-agent-helper-1",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// A question. `true` means the answer may be visible while it's typed.
    Question(String, bool),
    Info(String),
    Problem(String),
    Success,
    Failure,
}

/// Undoes the backslashes that the helper puts in front of special characters.
fn unescape(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.bytes().peekable();
    while let Some(byte) = rest.next() {
        if byte != b'\\' {
            bytes.push(byte);
            continue;
        }
        match rest.next() {
            Some(b'n') => bytes.push(b'\n'),
            Some(b't') => bytes.push(b'\t'),
            Some(b'r') => bytes.push(b'\r'),
            Some(digit @ b'0'..=b'7') => {
                let mut value = u32::from(digit - b'0');
                for _ in 0..2 {
                    match rest.peek() {
                        Some(next @ b'0'..=b'7') => {
                            value = value * 8 + u32::from(next - b'0');
                            rest.next();
                        }
                        _ => break,
                    }
                }
                bytes.push(value as u8);
            }
            Some(other) => bytes.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn parse(line: &str) -> Option<Line> {
    let line = unescape(line.trim_end());
    let after = |start: &str| line.strip_prefix(start).map(str::to_owned);
    if let Some(text) = after("PAM_PROMPT_ECHO_OFF ") {
        Some(Line::Question(text, false))
    } else if let Some(text) = after("PAM_PROMPT_ECHO_ON ") {
        Some(Line::Question(text, true))
    } else if let Some(text) = after("PAM_ERROR_MSG ") {
        Some(Line::Problem(text))
    } else if let Some(text) = after("PAM_TEXT_INFO ") {
        Some(Line::Info(text))
    } else if line.starts_with("SUCCESS") {
        Some(Line::Success)
    } else if line.starts_with("FAILURE") {
        Some(Line::Failure)
    } else {
        None
    }
}

type Pipes = (Box<dyn Read + Send>, Box<dyn Write + Send>, Option<Child>);

fn connect(user: &str) -> io::Result<Pipes> {
    if Path::new(SOCKET).exists() {
        match UnixStream::connect(SOCKET) {
            Ok(mut stream) => {
                writeln!(stream, "{user}")?;
                return Ok((Box::new(stream.try_clone()?), Box::new(stream), None));
            }
            Err(error) => tracing::warn!("{SOCKET}: {error}"),
        }
    }
    let place = PLACES
        .iter()
        .find(|place| Path::new(place).is_file())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "polkit's helper is missing"))?;
    let mut child = Command::new(place)
        .arg(user)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    match (child.stdout.take(), child.stdin.take()) {
        (Some(output), Some(input)) => Ok((Box::new(output), Box::new(input), Some(child))),
        _ => Err(io::Error::other("the helper has no pipes")),
    }
}

fn talk(
    user: &str,
    cookie: &str,
    lines: &Sender<Line>,
    answers: &Receiver<String>,
) -> io::Result<()> {
    let (output, mut input, child) = connect(user)?;
    // This goes through the pipe and not the command line, where everyone could read it.
    writeln!(input, "{cookie}")?;
    for line in BufReader::new(output).lines() {
        let Some(line) = parse(&line?) else { continue };
        let is_question = matches!(line, Line::Question(..));
        let is_end = matches!(line, Line::Success | Line::Failure);
        if lines.send_blocking(line).is_err() || is_end {
            break;
        }
        if is_question {
            match answers.recv_blocking() {
                Ok(answer) => writeln!(input, "{answer}")?,
                // Someone pressed Cancel.
                Err(_) => break,
            }
        }
    }
    drop(input);
    if let Some(mut child) = child {
        child.wait()?;
    }
    Ok(())
}

/// Starts checking one user. Dropping the returned channels stops it.
pub fn start(user: &str, cookie: &str) -> (Receiver<Line>, Sender<String>) {
    let (send_line, lines) = async_channel::unbounded();
    let (answers, receive_answer) = async_channel::unbounded();
    let (user, cookie) = (user.to_owned(), cookie.to_owned());
    thread::spawn(move || {
        if let Err(error) = talk(&user, &cookie, &send_line, &receive_answer) {
            let _ = send_line.send_blocking(Line::Problem(error.to_string()));
        }
    });
    (lines, answers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_the_helper() {
        assert_eq!(
            parse("PAM_PROMPT_ECHO_OFF Password: \n"),
            Some(Line::Question("Password:".into(), false))
        );
        assert_eq!(parse("SUCCESS"), Some(Line::Success));
        assert_eq!(parse("something else"), None);
        assert_eq!(
            parse("PAM_ERROR_MSG Zu sp\\303\\244t\\n"),
            Some(Line::Problem("Zu spät\n".into()))
        );
    }

    #[test]
    fn strange_backslashes_are_harmless() {
        for text in ["\\", "\\9", "\\1", "a\\", "\\777"] {
            unescape(text);
        }
    }
}
