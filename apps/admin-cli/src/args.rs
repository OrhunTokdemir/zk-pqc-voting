// SPDX-License-Identifier: MIT OR Apache-2.0

//! The command line. No option takes a secret: arguments are visible to every program on the computer and
//! stay in the shell's history.

use std::path::PathBuf;

use zkv_core::ElectionId;

use crate::text::Lang;

pub const USAGE: &str = "\
usage: admin-cli [options] <command>

  keygen                              make the administration's key (ADMIN_KEY_PATH), encrypted
  panel [--open]                      run the panel on this computer (ADMIN_PANEL_URL) and sign with its buttons
                                      (--open: open it in the browser)
  pending                             list what waits for a signature
  sign election <id>                  publish a draft of the panel
  sign preparation-end <id> [--at T]  end the preparation early (T: Unix seconds; default: in 2 minutes)
  sign voting-root <id>               open the voting to the prepared voters
  sign result <id>                    verify the result folder here, then sign the result
  sign ohttp-keys <file> [--days N] [--out FILE] [--replace]
                                      sign the output of `ohttp-gateway print-key-config` (`-`: standard
                                      input) into OHTTP_KEYS_SIGNED_PATH or FILE, valid N days (default 30)

options:
  --lang tr|en   language of the messages (default: from LANG)
  --key FILE     another key file than ADMIN_KEY_PATH
  --dev-seed     development only (APP_ENV=dev): sign with the key of `make keys-dev`
  --yes          only with --dev-seed: confirm without asking (automated elections with fake voters)

Every command shows what it signs and asks for a confirmation word; the panel asks with a button. Run it from the repository root.";

/// Longest validity of a signed OHTTP key configuration.
const MAX_DAYS: u32 = 366;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Keygen,
    /// The panel and its signing service. `open`: show it in the person's browser.
    Panel {
        open: bool,
    },
    Pending,
    SignElection(ElectionId),
    SignPreparationEnd {
        id: ElectionId,
        at: Option<u64>,
    },
    SignVotingRoot(ElectionId),
    SignResult(ElectionId),
    SignOhttpKeys {
        input: PathBuf,
        output: Option<PathBuf>,
        days: u32,
        replace: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Args {
    pub command: Command,
    pub lang: Option<Lang>,
    pub key: Option<PathBuf>,
    pub dev_seed: bool,
    pub yes: bool,
}

/// Parses the arguments after the program's name. `Err` is what is wrong, for the usage message.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut words = Vec::new();
    let (mut lang, mut key, mut dev_seed, mut yes) = (None, None, false, false);
    let (mut at, mut days, mut output, mut replace) = (None, None, None, false);
    let mut open = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => words = vec!["help".to_owned()],
            "--lang" => lang = Some(Lang::parse(&value()?).ok_or("--lang: tr or en")?),
            "--key" => key = Some(PathBuf::from(value()?)),
            "--dev-seed" => dev_seed = true,
            "--yes" => yes = true,
            "--at" => {
                at = Some(
                    value()?
                        .parse::<u64>()
                        .map_err(|_| "--at: a Unix time in seconds")?,
                );
            }
            "--days" => {
                days = Some(
                    value()?
                        .parse::<u32>()
                        .ok()
                        .filter(|d| (1..=MAX_DAYS).contains(d))
                        .ok_or_else(|| format!("--days: 1 to {MAX_DAYS}"))?,
                );
            }
            "--out" => output = Some(PathBuf::from(value()?)),
            "--replace" => replace = true,
            "--open" => open = true,
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            _ => words.push(arg),
        }
    }
    let election = |id: &str| {
        ElectionId::from_hex(id).map_err(|_| "an election id is 56 hex digits".to_owned())
    };
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let command = match words.as_slice() {
        [] => return Err("no command".into()),
        ["help"] => Command::Help,
        ["keygen"] => Command::Keygen,
        ["panel"] => Command::Panel {
            open: std::mem::take(&mut open),
        },
        ["pending"] => Command::Pending,
        ["sign", "election", id] => Command::SignElection(election(id)?),
        ["sign", "preparation-end", id] => Command::SignPreparationEnd {
            id: election(id)?,
            at: at.take(),
        },
        ["sign", "voting-root", id] => Command::SignVotingRoot(election(id)?),
        ["sign", "result", id] => Command::SignResult(election(id)?),
        ["sign", "ohttp-keys", input] => Command::SignOhttpKeys {
            input: input.into(),
            output: output.take(),
            days: days.take().unwrap_or(30),
            replace: std::mem::take(&mut replace),
        },
        _ => return Err(format!("unknown command: {}", words.join(" "))),
    };
    // An option the command did not use is a mistake, not something to ignore.
    for (left, name) in [
        (at.is_some(), "--at"),
        (days.is_some(), "--days"),
        (output.is_some(), "--out"),
        (replace, "--replace"),
        (open, "--open"),
    ] {
        if left {
            return Err(format!("{name} does not belong to this command"));
        }
    }
    if yes && !dev_seed {
        return Err("--yes works only with --dev-seed".into());
    }
    Ok(Args {
        command,
        lang,
        key,
        dev_seed,
        yes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(line: &str) -> Result<Args, String> {
        parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn commands_and_options() {
        let hex = "05".repeat(28);
        let id = ElectionId::from_hex(&hex).unwrap();
        assert_eq!(run("keygen").unwrap().command, Command::Keygen);
        assert_eq!(
            run("panel").unwrap().command,
            Command::Panel { open: false }
        );
        assert_eq!(
            run("panel --open").unwrap().command,
            Command::Panel { open: true }
        );
        assert_eq!(run("panel --help").unwrap().command, Command::Help);
        let a = run(&format!(
            "--lang tr sign preparation-end {hex} --at 1800000000"
        ))
        .unwrap();
        assert_eq!(a.lang, Some(Lang::Tr));
        assert_eq!(
            a.command,
            Command::SignPreparationEnd {
                id,
                at: Some(1_800_000_000)
            }
        );
        let a = run(&format!("sign result {hex} --dev-seed --yes")).unwrap();
        assert!(a.dev_seed && a.yes && a.key.is_none());
        assert_eq!(
            run("sign ohttp-keys - --days 90 --replace")
                .unwrap()
                .command,
            Command::SignOhttpKeys {
                input: "-".into(),
                output: None,
                days: 90,
                replace: true
            }
        );
    }

    #[test]
    fn mistakes_are_refused() {
        let hex = "05".repeat(28);
        for line in [
            String::new(),
            "sign".into(),
            "sign election".into(),
            "sign election 0505".into(),
            format!("sign election {hex} extra"),
            format!("sign election {hex} --at 5"),
            format!("sign preparation-end {hex} --at soon"),
            "sign ohttp-keys f --days 0".into(),
            "sign ohttp-keys f --days 9999".into(),
            "panel --lang fr".into(),
            "panel --password x".into(),
            "panel --key".into(),
            "pending --open".into(),
            // Confirming unattended is for the development key only.
            format!("sign result {hex} --yes"),
        ] {
            assert!(run(&line).is_err(), "{line}");
        }
    }
}
