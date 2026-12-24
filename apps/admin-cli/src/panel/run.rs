// SPDX-License-Identifier: MIT OR Apache-2.0

//! The program around the panel: the terminal, the listener and the end with Ctrl-C.

use std::sync::Arc;
use std::time::Duration;

use zkv_net::ServeOptions;

use super::browser::Browser;
use super::files::Files;
use super::{Address, LINK_SECS, Panel, router};
use crate::commands::KeySource;
use crate::flow::Flow;
use crate::terminal::Terminal;
use crate::text::Lang;

/// How often what ran out is let go ([`Panel::tick`]).
const TICK: Duration = Duration::from_secs(5);

/// Unlocks the key if it is locked, then prints a new link. Runs at the start and whenever the person at the
/// terminal presses Enter: only then is there a password question.
fn welcome(
    panel: &Panel,
    key: &KeySource,
    lang: Lang,
    terminal: &mut dyn Terminal,
    browser: Option<&Browser>,
) -> Result<(), String> {
    if !panel.is_unlocked() {
        let stays = matches!(key, KeySource::Dev(_));
        panel.unlock(key.unlock(lang, &panel.flow.trust.admin, terminal)?, stays);
    }
    let link = panel.new_link()?;
    let minutes = LINK_SECS / 60;
    terminal.say(&match lang {
        Lang::Tr => format!(
            "Panel bağlantısı ({minutes} dakika geçerli, bir kez kullanılır; kimseyle paylaşmayın):"
        ),
        Lang::En => {
            format!("Panel link (valid for {minutes} minutes, works once; do not share it):")
        }
    });
    terminal.say(&format!("  {link}"));
    // Without a browser the person still has the printed link.
    if let Some(Err(e)) = browser.map(|b| b.show(&link)) {
        terminal.say(&match lang {
            Lang::Tr => format!("Tarayıcı açılamadı ({e}); bağlantıyı siz açın."),
            Lang::En => format!("The browser could not be opened ({e}); open the link yourself."),
        });
    }
    terminal.say(lang.pick(
        "Enter: anahtarın kilidini aç, yeni bağlantı yaz. Ctrl-C: paneli kapat.",
        "Enter: unlock the key, print a new link. Ctrl-C: close the panel.",
    ));
    Ok(())
}

/// Runs the panel until Ctrl-C. Everything that can be wrong with the settings is checked before the password
/// is asked for.
pub async fn run(
    flow: Flow,
    address: Address,
    files: Files,
    key: KeySource,
    lang: Lang,
    mut terminal: Box<dyn Terminal + Send>,
    browser: Option<Browser>,
) -> Result<(), String> {
    let options = ServeOptions {
        tls: None,
        keep_alive: true,
    };
    let listener = zkv_net::bind(address.bind, &options)
        .await
        .map_err(|e| format!("{}: {e}", address.origin()))?;
    let panel = Panel::new(
        flow,
        address,
        files,
        lang,
        Arc::new(|line: &str| println!("{line}")),
    );
    let browser = browser.map(Arc::new);
    welcome(&panel, &key, lang, terminal.as_mut(), browser.as_deref())?;

    // Reading the terminal blocks, so it has a thread of its own. It ends with the program.
    let at_terminal = panel.clone();
    let opener = browser.clone();
    std::thread::spawn(move || {
        while terminal.wait_for_enter().is_ok() {
            if let Err(e) = welcome(
                &at_terminal,
                &key,
                lang,
                terminal.as_mut(),
                opener.as_deref(),
            ) {
                terminal.say(&e);
            }
        }
    });
    let ticking = panel.clone();
    let ticker = tokio::spawn(async move {
        loop {
            tokio::time::sleep(TICK).await;
            ticking.tick().await;
        }
    });
    let served = zkv_net::serve(listener, router(panel.clone())?, options, async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await;
    ticker.abort();
    panel.close().await;
    if let Some(b) = browser {
        b.forget();
    }
    served.map_err(|e| e.to_string())
}
