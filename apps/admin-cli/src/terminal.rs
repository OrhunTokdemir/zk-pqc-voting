// SPDX-License-Identifier: MIT OR Apache-2.0

//! The conversation with the person at the keyboard. Questions are asked on the controlling terminal
//! (`/dev/tty`), not on standard input and output: they work when the output goes to a file, and a pipe
//! cannot answer them. A password is read without showing it.

use std::fs::File;
use std::io::{Read as _, Write as _};

use rustix::termios::{
    LocalModes, OptionalActions, SpecialCodeIndex, Termios, tcgetattr, tcsetattr,
};
use zeroize::Zeroizing;

use crate::text::Lang;

/// How a command talks to the administration.
pub trait Terminal {
    /// One line of output.
    fn say(&mut self, line: &str);
    /// A password, not shown while it is typed.
    fn password(&mut self, prompt: &str) -> Result<Zeroizing<String>, String>;
    /// Asks for `word` before something is signed. `Err` unless exactly that word is typed.
    fn confirm(&mut self, lang: Lang, word: &str) -> Result<(), String>;
    /// Waits until Enter is pressed. `Err` when nobody can press it (any more).
    fn wait_for_enter(&mut self) -> Result<(), String>;
}

/// What a refused or missing confirmation says.
pub fn not_confirmed(lang: Lang) -> String {
    lang.pick(
        "onaylanmadı: hiçbir şey imzalanmadı",
        "not confirmed: nothing was signed",
    )
    .into()
}

/// The question [`Terminal::confirm`] asks.
fn question(lang: Lang, word: &str) -> String {
    match lang {
        Lang::Tr => format!("İmzalamak için {word} yazın: "),
        Lang::En => format!("Type {word} to sign: "),
    }
}

/// Longest answer.
const MAX_ANSWER: usize = 1024;

/// The controlling terminal. Output goes to standard output, questions to `/dev/tty`.
pub struct Tty(File);

impl Tty {
    pub fn open() -> Result<Self, String> {
        File::options()
            .read(true)
            .write(true)
            .open("/dev/tty")
            .map(Self)
            .map_err(|_| "there is no terminal to ask on; run this from a terminal".into())
    }

    fn line(&mut self) -> Result<String, String> {
        let mut bytes = Vec::new();
        let mut byte = [0u8; 1];
        while self.0.read(&mut byte).map_err(|e| e.kind().to_string())? == 1 {
            if byte[0] == b'\n' || bytes.len() >= MAX_ANSWER {
                break;
            }
            bytes.push(byte[0]);
        }
        String::from_utf8(bytes).map_err(|_| "the answer is not text".into())
    }
}

/// Puts the terminal's settings back, also after an error.
struct Restore<'a>(&'a File, Termios);

impl Drop for Restore<'_> {
    fn drop(&mut self) {
        let _ = tcsetattr(self.0, OptionalActions::Flush, &self.1);
    }
}

/// What one typed byte does to a hidden line: `None` while it goes on.
fn hidden_key(line: &mut Zeroizing<Vec<u8>>, byte: u8) -> Option<Result<(), String>> {
    match byte {
        b'\n' | b'\r' => return Some(Ok(())),
        // Ctrl-C, Ctrl-D: the terminal does not turn them into signals while the line is hidden, so that
        // its settings are always put back.
        0x03 | 0x04 => return Some(Err("cancelled".into())),
        // Backspace: the last character, which may have several bytes.
        0x08 | 0x7F => {
            while let Some(b) = line.pop() {
                if b & 0xC0 != 0x80 {
                    break;
                }
            }
        }
        // Ctrl-U: the whole line.
        0x15 => {
            for b in line.iter_mut() {
                *b = 0;
            }
            line.clear();
        }
        b if line.len() < MAX_ANSWER => line.push(b),
        _ => return Some(Err("the password is too long".into())),
    }
    None
}

impl Terminal for Tty {
    fn say(&mut self, line: &str) {
        println!("{line}");
    }

    fn password(&mut self, prompt: &str) -> Result<Zeroizing<String>, String> {
        let failed = |_| "the terminal's settings cannot be changed".to_owned();
        let before = tcgetattr(&self.0).map_err(failed)?;
        let mut hidden = before.clone();
        hidden
            .local_modes
            .remove(LocalModes::ECHO | LocalModes::ECHONL | LocalModes::ICANON | LocalModes::ISIG);
        hidden.special_codes[SpecialCodeIndex::VMIN] = 1;
        hidden.special_codes[SpecialCodeIndex::VTIME] = 0;
        let tty = self.0.try_clone().map_err(|e| e.kind().to_string())?;
        let restore = Restore(&tty, before);
        tcsetattr(&tty, OptionalActions::Flush, &hidden).map_err(failed)?;
        write!(self.0, "{prompt}").map_err(|e| e.kind().to_string())?;

        // Enough room from the start: growing would leave copies in freed memory.
        let mut line = Zeroizing::new(Vec::with_capacity(MAX_ANSWER));
        let mut byte = Zeroizing::new([0u8; 1]);
        let outcome = loop {
            match self.0.read(byte.as_mut()) {
                Ok(1) => {
                    if let Some(end) = hidden_key(&mut line, byte[0]) {
                        break end;
                    }
                }
                Ok(_) => break Err("cancelled".into()),
                Err(e) => break Err(e.kind().to_string()),
            }
        };
        drop(restore);
        let _ = writeln!(self.0);
        outcome?;
        std::str::from_utf8(&line)
            .map(|s| Zeroizing::new(s.to_owned()))
            .map_err(|_| "the password is not text".into())
    }

    fn confirm(&mut self, lang: Lang, word: &str) -> Result<(), String> {
        write!(self.0, "{}", question(lang, word)).map_err(|e| e.kind().to_string())?;
        if self.line()?.trim() == word {
            Ok(())
        } else {
            Err(not_confirmed(lang))
        }
    }

    fn wait_for_enter(&mut self) -> Result<(), String> {
        let mut byte = [0u8; 1];
        loop {
            match self.0.read(&mut byte) {
                Ok(1) if byte[0] == b'\n' => return Ok(()),
                Ok(1) => {}
                Ok(_) => return Err("the terminal was closed".into()),
                Err(e) => return Err(e.kind().to_string()),
            }
        }
    }
}

/// Development only (`--yes` with `--dev-seed`): shows everything and confirms by itself. Used by the
/// automated elections with fake voters. A program that started the panel this way presses Enter for a new
/// link by writing a line to standard input (scripts/demo).
pub struct Unattended;

impl Terminal for Unattended {
    fn say(&mut self, line: &str) {
        println!("{line}");
    }

    fn password(&mut self, _: &str) -> Result<Zeroizing<String>, String> {
        Err("no password can be asked for in an unattended run".into())
    }

    fn confirm(&mut self, _: Lang, word: &str) -> Result<(), String> {
        println!("{word} (--yes)");
        Ok(())
    }

    fn wait_for_enter(&mut self) -> Result<(), String> {
        match std::io::stdin().read_line(&mut String::new()) {
            Ok(1..) => Ok(()),
            _ => Err("nobody is at the terminal".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(bytes: &[u8]) -> Result<String, String> {
        let mut line = Zeroizing::new(Vec::new());
        for b in bytes {
            if let Some(end) = hidden_key(&mut line, *b) {
                return end.map(|()| String::from_utf8(line.to_vec()).unwrap());
            }
        }
        panic!("the line did not end");
    }

    #[test]
    fn a_hidden_line_can_be_edited_and_cancelled() {
        assert_eq!(typed(b"secret\n").unwrap(), "secret");
        assert_eq!(typed(b"secrey\x7Ft\r").unwrap(), "secret");
        // "ş" has two bytes; one backspace removes both. On an empty line it does nothing.
        assert_eq!(typed("aş\u{8}\u{8}\u{8}b\n".as_bytes()).unwrap(), "b");
        assert_eq!(typed(b"wrong\x15right\n").unwrap(), "right");
        assert!(typed(b"secret\x03").is_err());
        assert!(typed(b"\x04").is_err());
        assert!(typed(&[b'a'; MAX_ANSWER + 1]).is_err());
    }
}
