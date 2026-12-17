// SPDX-License-Identifier: MIT OR Apache-2.0

//! `admin-cli`: the administration's signing tool (see the library's documentation and `--help`).
//!
//! Configuration comes from `.env.example` defaults overlaid by `.env` (crates/config). Keys used:
//! `ADMIN_KEY_PATH`, `ADMIN_PANEL_URL`, `ADMIN_API_URL`, `VOTING_SERVER_URL`, `EDEVLET_URL`,
//! `EDEVLET_ANON_URL` (each with its `_CA_PATH` for https), `EDEVLET_ALLOWED_ORIGINS` (its first entry is sent
//! as the origin), the three public keys (`ADMIN_`, `EDEVLET_`, `SERVER_MLDSA_PUBLIC_KEY_FILE`), `ETH_PROFILE`,
//! `ARWEAVE_PROFILE`, `OHTTP_KEYS_SIGNED_PATH`, and with `--dev-seed` `DEV_ADMIN_MLDSA_SEED_FILE`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use zk_pqc_voting_admin_cli::args::{Args, Command, USAGE, parse};
use zk_pqc_voting_admin_cli::clients::Clients;
use zk_pqc_voting_admin_cli::commands::{App, KeySource};
use zk_pqc_voting_admin_cli::flow::Flow;
use zk_pqc_voting_admin_cli::keyfile;
use zk_pqc_voting_admin_cli::panel::browser::Browser;
use zk_pqc_voting_admin_cli::panel::files::{BUILD, Files};
use zk_pqc_voting_admin_cli::panel::{self, Address};
use zk_pqc_voting_admin_cli::sign::Trust;
use zk_pqc_voting_admin_cli::terminal::{Terminal, Tty, Unattended};
use zk_pqc_voting_admin_cli::text::Lang;
use zkv_config::Config;
use zkv_net::settings;

/// Asks for the new key's password twice and writes the key file.
fn keygen(path: &Path, lang: Lang, terminal: &mut dyn Terminal) -> Result<(), String> {
    if path.symlink_metadata().is_ok() {
        return Err(format!(
            "{}: {}",
            path.display(),
            lang.pick(
                "var; hiçbir şey değiştirilmedi",
                "exists already; nothing was changed"
            )
        ));
    }
    terminal.say(&match lang {
        Lang::Tr => format!(
            "Yönetim anahtarı {} dosyasına, parolayla şifreli yazılacak.\nParola en az {} karakter olmalı. \
             Unutulursa ya da dosya kaybolursa anahtar kurtarılamaz: dosyanın bir yedeğini ayrı yerde \
             saklayın.",
            path.display(),
            keyfile::MIN_PASSWORD_CHARS
        ),
        Lang::En => format!(
            "The administration's key will be written to {}, encrypted with a password.\nThe password needs \
             at least {} characters. If it or the file is lost, the key is lost: keep a copy of the file in \
             another place.",
            path.display(),
            keyfile::MIN_PASSWORD_CHARS
        ),
    });
    let first = terminal.password(lang.pick("Yeni parola: ", "New password: "))?;
    if keyfile::password_is_weak(&first) {
        return Err(lang
            .pick("parola çok kısa", "the password is too short")
            .into());
    }
    let second = terminal.password(lang.pick("Yeniden: ", "Again: "))?;
    if *first != *second {
        return Err(lang
            .pick("parolalar aynı değil", "the passwords differ")
            .into());
    }
    let public = keyfile::create(path, &first)?;
    let public_path = keyfile::public_key_path(path);
    terminal.say(&match lang {
        Lang::Tr => format!(
            "Açık anahtar: {}\nParmak izi (SHA-256): {}\nServislerin ADMIN_MLDSA_PUBLIC_KEY_FILE ayarı bu \
             açık anahtar dosyasını göstermeli; parmak izini karşılaştırın.",
            public_path.display(),
            keyfile::fingerprint(&public)
        ),
        Lang::En => format!(
            "Public key: {}\nFingerprint (SHA-256): {}\nThe services' ADMIN_MLDSA_PUBLIC_KEY_FILE must point \
             to this public key file; compare the fingerprint.",
            public_path.display(),
            keyfile::fingerprint(&public)
        ),
    });
    Ok(())
}

async fn run(args: Args, lang: Lang, config: &Config) -> Result<(), String> {
    let mut terminal: Box<dyn Terminal + Send> = if args.yes {
        Box::new(Unattended)
    } else {
        Box::new(Tty::open()?)
    };
    let key_path = match args.key {
        Some(path) => path,
        None => config.path("ADMIN_KEY_PATH").map_err(settings::message)?,
    };
    if args.command == Command::Keygen {
        return keygen(&key_path, lang, terminal.as_mut());
    }
    let key = if args.dev_seed {
        if !settings::is_dev(config) {
            return Err("--dev-seed is for development only (APP_ENV=dev)".into());
        }
        KeySource::Dev(Arc::new(settings::signing_key(
            config,
            "DEV_ADMIN_MLDSA_SEED_FILE",
        )?))
    } else {
        KeySource::File(key_path)
    };
    let flow = Flow {
        trust: Trust::from_config(config)?,
        clients: Clients::from_config(config)?,
        clock: Arc::new(settings::now),
    };
    if let Command::Panel { open } = args.command {
        let url = config
            .require("ADMIN_PANEL_URL")
            .map_err(settings::message)?;
        let files = Files::load(&config.root().join(BUILD))?;
        let browser = open.then(|| Browser::new(config.root()));
        return panel::run(
            flow,
            Address::parse(url)?,
            files,
            key,
            lang,
            terminal,
            browser,
        )
        .await;
    }
    let mut app = App {
        lang,
        flow,
        key,
        terminal: terminal.as_mut(),
    };
    match args.command {
        Command::Help | Command::Keygen | Command::Panel { .. } => Ok(()),
        Command::Pending => app.pending().await,
        Command::SignElection(id) => app.sign_election(&id).await,
        Command::SignPreparationEnd { id, at } => app.sign_preparation_end(&id, at).await,
        Command::SignVotingRoot(id) => app.sign_voting_root(&id).await,
        Command::SignResult(id) => app.sign_result(&id).await,
        Command::SignOhttpKeys {
            input,
            output,
            days,
            replace,
        } => {
            let output: PathBuf = match output {
                Some(path) => path,
                None if config
                    .get("OHTTP_KEYS_SIGNED_PATH")
                    .is_some_and(|v| !v.is_empty()) =>
                {
                    config
                        .path("OHTTP_KEYS_SIGNED_PATH")
                        .map_err(settings::message)?
                }
                None => return Err("give --out FILE, or set OHTTP_KEYS_SIGNED_PATH".into()),
            };
            app.sign_ohttp_keys(&input, &output, days, replace)
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("admin-cli: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if args.command == Command::Help {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let lang = args
        .lang
        .unwrap_or_else(|| Lang::from_env(std::env::var("LANG").ok().as_deref()));
    let outcome = match std::env::current_dir() {
        Err(_) => Err("no working directory".to_owned()),
        Ok(root) => match zkv_config::load(&root) {
            Err(e) => Err(e.message().to_owned()),
            Ok(config) => run(args, lang, &config).await,
        },
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("admin-cli: {e}");
            ExitCode::FAILURE
        }
    }
}
