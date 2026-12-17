// SPDX-License-Identifier: MIT OR Apache-2.0

//! Opens the panel in the person's browser (`panel --open`).
//!
//! The login link must not become a program's argument: every user of the computer can list those. So the
//! browser is given the name of a file that only this user can read, and the page in it leads to the link.
//! The file is deleted soon after; the link itself works once and for two minutes.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// How long the file stays for the browser to read it.
const KEEP: Duration = Duration::from_secs(30);

/// The program that opens a file with the person's browser.
const OPENER: &str = if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

/// Where the page for the browser is written, and what opens it.
pub struct Browser {
    /// Not below a hidden folder: a browser installed as a snap cannot read those.
    page: PathBuf,
    opener: &'static str,
}

impl Browser {
    /// `root` is the repository; the page goes to its git-ignored `data/panel/`.
    pub fn new(root: &Path) -> Self {
        Self {
            page: root.join("data/panel/open.html"),
            opener: OPENER,
        }
    }

    /// Shows `link`. `Err` when there is no program to open it with or the file cannot be written.
    pub fn show(&self, link: &str) -> Result<(), String> {
        self.write(link).map_err(|e| e.kind().to_string())?;
        let opened = Command::new(self.opener)
            .arg(&self.page)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match opened {
            Ok(child) => child,
            Err(e) => {
                self.forget();
                return Err(format!("{}: {}", self.opener, e.kind()));
            }
        };
        let page = self.page.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            std::thread::sleep(KEEP);
            let _ = fs::remove_file(page);
        });
        Ok(())
    }

    /// Deletes the page.
    pub fn forget(&self) {
        let _ = fs::remove_file(&self.page);
    }

    /// Writes the page as a new file with mode 0600, in a folder with mode 0700. `link` is the panel's own
    /// address and a token in hex, so there is nothing to escape in it.
    fn write(&self, link: &str) -> std::io::Result<()> {
        if let Some(dir) = self.page.parent() {
            DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        }
        // Never into a file or through a link that is already there.
        self.forget();
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&self.page)?;
        write!(
            file,
            "<!doctype html><meta charset=\"utf-8\"><meta name=\"referrer\" content=\"no-referrer\">\
             <meta http-equiv=\"refresh\" content=\"0;url={link}\"><title>…</title>"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    fn browser(name: &str, opener: &'static str) -> Browser {
        let root = std::env::temp_dir().join(format!("zkv-browser-{}-{name}", std::process::id()));
        Browser {
            opener,
            ..Browser::new(&root)
        }
    }

    /// Removes the test's folder in the system's temporary directory.
    fn clean(b: &Browser) {
        let _ = fs::remove_dir_all(b.page.ancestors().nth(3).unwrap());
    }

    #[test]
    fn the_page_is_for_this_user_only_and_leads_to_the_link() {
        let b = browser("page", "true");
        // What was there before is replaced, not written into.
        for link in [
            "http://127.0.0.1:3001/#login=aa",
            "http://127.0.0.1:3001/#login=bb",
        ] {
            b.show(link).unwrap();
            let page = fs::read_to_string(&b.page).unwrap();
            assert!(page.contains(&format!("0;url={link}\"")));
            let mode = fs::metadata(&b.page).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        b.forget();
        assert!(!b.page.exists());
        clean(&b);
    }

    #[test]
    fn without_an_opener_nothing_is_left_behind() {
        let b = browser("none", "zkv-no-such-program");
        assert!(b.show("http://127.0.0.1:3001/#login=aa").is_err());
        assert!(!b.page.exists());
        clean(&b);
    }
}
