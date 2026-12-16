// SPDX-License-Identifier: MIT OR Apache-2.0

//! The commands of the terminal. Each one that signs does the same things in this order: prepare (fetch and
//! check, [`crate::flow`]), show, ask for the confirmation word, then sign and send. Nothing is sent between
//! a failed check and the end of the command.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zkv_api::API_VERSION;
use zkv_api::admin::{DraftList, ElectionSummaries, LOGIN_FRAGMENT, SignatureGate};
use zkv_api::images::{CandidateImage, ImageType};
use zkv_api::ohttp::{OhttpKeysResponse, verify_ohttp_keys};
use zkv_core::ElectionId;
use zkv_core::statement::{KeyConfigBytes, OhttpKeys, Signed};
use zkv_pq_crypto::hash::sha256;
use zkv_pq_crypto::mldsa::{PublicKey, SigningKey};

use crate::clients::{Failure, Session, login};
use crate::flow::{self, Flow, Kind, NotSent, Prepared, Scratch};
use crate::keyfile;
use crate::terminal::Terminal;
use crate::text::{Lang, clean, time};

/// Where the administration's key comes from.
pub enum KeySource {
    /// The encrypted key file; its password is asked for.
    File(PathBuf),
    /// The development key (`make keys-dev`), only with `APP_ENV=dev`.
    Dev(Arc<SigningKey>),
}

impl KeySource {
    /// The administration's key; asks for the password of a key file. It must be `trusted`, the key the
    /// services trust: anything else would be refused by all of them, and is a mix-up of files here.
    pub fn unlock(
        &self,
        lang: Lang,
        trusted: &PublicKey,
        terminal: &mut dyn Terminal,
    ) -> Result<Arc<SigningKey>, String> {
        let key = match self {
            Self::Dev(key) => Arc::clone(key),
            Self::File(path) => {
                let prompt = match lang {
                    Lang::Tr => format!("{} parolası: ", path.display()),
                    Lang::En => format!("Password of {}: ", path.display()),
                };
                let password = terminal.password(&prompt)?;
                Arc::new(keyfile::open(path, &password)?)
            }
        };
        if key.public_key() != trusted {
            return Err(lang
                .pick(
                    "bu anahtar, ayarlardaki yönetim anahtarı (ADMIN_MLDSA_PUBLIC_KEY_FILE) değil",
                    "this key is not the administration key of the settings (ADMIN_MLDSA_PUBLIC_KEY_FILE)",
                )
                .into());
        }
        Ok(key)
    }
}

/// Everything a command needs.
pub struct App<'a> {
    pub lang: Lang,
    pub flow: Flow,
    pub key: KeySource,
    /// The panel's address, for the login link.
    pub panel: String,
    pub terminal: &'a mut dyn Terminal,
}

impl App<'_> {
    fn say(&mut self, tr: &str, en: &str) {
        self.terminal.say(self.lang.pick(tr, en));
    }

    fn say_all(&mut self, lines: Vec<String>) {
        for line in lines {
            self.terminal.say(&line);
        }
    }

    fn unlock(&mut self) -> Result<Arc<SigningKey>, String> {
        self.key
            .unlock(self.lang, &self.flow.trust.admin, self.terminal)
    }

    /// A session with the admin API for one command; the caller closes it.
    async fn session(&self, key: &SigningKey) -> Result<Session, String> {
        Session::open(&self.flow.clients.admin_api, key)
            .await
            .map_err(Failure::into_text)
    }

    /// Prints everything that will be signed.
    fn show(&mut self, prepared: &Prepared) {
        self.say_all(prepared.lines().iter().map(|l| l.terminal()).collect());
    }

    fn confirm(&mut self) -> Result<(), String> {
        self.terminal
            .confirm(self.lang, self.lang.confirmation_word())
    }

    /// `login`: a link that opens the panel once.
    pub async fn login(&mut self) -> Result<(), String> {
        let key = self.unlock()?;
        let login = login(&self.flow.clients.admin_api, &key)
            .await
            .map_err(Failure::into_text)?;
        let minutes = login.expires_in / 60;
        self.terminal.say(&match self.lang {
            Lang::Tr => format!(
                "Panel bağlantısı ({minutes} dakika geçerli, bir kez kullanılır; kimseyle paylaşmayın):"
            ),
            Lang::En => format!(
                "Panel link (valid for {minutes} minutes, works once; do not share it):"
            ),
        });
        // The part after `#` stays in the browser: it is in no request line and no server's log.
        self.terminal.say(&format!(
            "{}/{LOGIN_FRAGMENT}{}",
            self.panel.trim_end_matches('/'),
            clean(&login.token)
        ));
        Ok(())
    }

    /// `pending`: what waits for the administration's signature, with the command for each.
    pub async fn pending(&mut self) -> Result<(), String> {
        let key = self.unlock()?;
        let session = self.session(&key).await?;
        let read = async {
            Ok::<_, Failure>((
                session.get::<DraftList>("/v1/admin/drafts").await?,
                session
                    .get::<ElectionSummaries>("/v1/admin/elections")
                    .await?,
            ))
        }
        .await;
        session.close().await;
        let (drafts, elections) = read.map_err(Failure::into_text)?;

        let mut waiting = Vec::new();
        for d in drafts.drafts {
            let what = self.lang.pick("bildirge taslağı", "draft manifest");
            waiting.push((d.name, what, Kind::Election, d.election_id));
        }
        for e in elections.elections {
            for (gate, what, kind) in [
                (
                    e.gates.voting_root,
                    self.lang.pick("oylama kökü", "voting root"),
                    Kind::VotingRoot,
                ),
                (
                    e.gates.result,
                    self.lang.pick("sonuç", "result"),
                    Kind::Result,
                ),
            ] {
                if gate == SignatureGate::Waiting {
                    waiting.push((e.name.clone(), what, kind, e.election_id));
                }
            }
        }
        if waiting.is_empty() {
            self.say(
                "İmza bekleyen bir şey yok.",
                "Nothing waits for a signature.",
            );
        }
        for (name, what, kind, id) in waiting {
            self.terminal.say(&format!("{} — {what}", clean(&name)));
            self.terminal
                .say(&format!("  {}", flow::command(kind, &id, None)));
        }
        Ok(())
    }

    /// `sign election`: the draft becomes the election's manifest. It goes to e-Devlet first (which will
    /// build the list of eligible voters), then, with the pictures, to the voting server.
    pub async fn sign_election(&mut self, id: &ElectionId) -> Result<(), String> {
        let key = self.unlock()?;
        let session = self.session(&key).await?;
        let prepared = self.flow.election(self.lang, &session, id).await;
        session.close().await;
        let prepared = prepared?;

        self.show(&prepared);
        // The signature covers the pictures by their hashes: here they can be looked at first.
        let scratch = Scratch::new()?;
        self.show_pictures(&scratch, prepared.images())?;
        self.confirm()?;
        drop(scratch);
        self.send(prepared, &key).await?;
        self.say(
            "Bildirge imzalandı ve yayımlandı.",
            "The manifest is signed and published.",
        );
        Ok(())
    }

    /// Writes the pictures into `to` and says where they are.
    fn show_pictures(&mut self, to: &Scratch, images: &[CandidateImage]) -> Result<(), String> {
        for i in images {
            let kind = match ImageType::of(&i.data.0) {
                Some(ImageType::Png) => "png",
                _ => "jpg",
            };
            let path = to.write(&format!("{}.{kind}", i.number), &i.data.0)?;
            self.terminal.say(&match self.lang {
                Lang::Tr => format!("{}. adayın resmi: {}", i.number, path.display()),
                Lang::En => format!("Picture of candidate {}: {}", i.number, path.display()),
            });
        }
        Ok(())
    }

    /// `sign preparation-end`: the preparation ends at `at`, or [`flow::DEFAULT_LEAD`] seconds from now.
    /// e-Devlet first (no new permits), then the voting server (no new commitments).
    pub async fn sign_preparation_end(
        &mut self,
        id: &ElectionId,
        at: Option<u64>,
    ) -> Result<(), String> {
        let key = self.unlock()?;
        let session = self.session(&key).await?;
        let prepared = self.flow.preparation_end(self.lang, &session, id, at).await;
        session.close().await;
        let prepared = prepared?;

        self.show(&prepared);
        self.confirm()?;
        self.send(prepared, &key).await?;
        self.say(
            "Hazırlığın yeni bitişi imzalandı ve iki servise iletildi.",
            "The new end of the preparation is signed and sent to both services.",
        );
        Ok(())
    }

    /// `sign voting-root`: the frozen list of prepared voters.
    pub async fn sign_voting_root(&mut self, id: &ElectionId) -> Result<(), String> {
        let prepared = self.flow.voting_root(self.lang, id).await?;
        self.show(&prepared);
        let key = self.unlock()?;
        self.confirm()?;
        self.send(prepared, &key).await?;
        self.say(
            "Oylama kökü imzalandı; oylama ilan edilen saatte başlar.",
            "The voting root is signed; voting starts at the announced time.",
        );
        Ok(())
    }

    /// `sign result`: asks for the signature only after the whole result folder was verified on this
    /// computer.
    pub async fn sign_result(&mut self, id: &ElectionId) -> Result<(), String> {
        let key = self.unlock()?;
        self.say(
            "Sonuç klasörü indiriliyor ve bu bilgisayarda doğrulanıyor…",
            "Downloading the result folder and verifying it on this computer…",
        );
        let session = self.session(&key).await?;
        let prepared = self
            .flow
            .result(self.lang, &session, id, Arc::new(|_| {}))
            .await;
        session.close().await;
        let prepared = prepared?;

        self.show(&prepared);
        self.confirm()?;
        self.send(prepared, &key).await?;
        self.say(
            "Sonuç imzalandı; yayımlanıyor.",
            "The result is signed and being published.",
        );
        Ok(())
    }

    /// Signs and sends what was confirmed. If only e-Devlet took it, says how to finish.
    async fn send(&mut self, prepared: Prepared, key: &SigningKey) -> Result<(), String> {
        let (kind, id) = (prepared.kind(), *prepared.election_id());
        let Err(e) = self.flow.sign_and_send(prepared, key).await else {
            return Ok(());
        };
        let NotSent {
            text,
            half,
            retry_at,
        } = e;
        if half {
            self.say(
                "e-Devlet imzayı aldı, oylama sunucusu almadı. Aynı komutu yeniden çalıştırın:",
                "e-Devlet took the signature, the voting server did not. Run the same command again:",
            );
            self.terminal
                .say(&format!("  {}", flow::command(kind, &id, retry_at)));
        }
        Err(text)
    }

    /// `sign ohttp-keys`: the gateway's key configuration, from the output of
    /// `ohttp-gateway print-key-config`. Writes the signed file the gateway is started with.
    pub fn sign_ohttp_keys(
        &mut self,
        input: &Path,
        output: &Path,
        days: u32,
        replace: bool,
    ) -> Result<(), String> {
        if output.exists() && !replace {
            return Err(match self.lang {
                Lang::Tr => format!("{}: var; değiştirmek için --replace", output.display()),
                Lang::En => format!("{}: exists; --replace replaces it", output.display()),
            });
        }
        let text = read_text(input)?;
        let keys = parse_key_config(&text)?;
        let not_after = self.flow.now() + u64::from(days) * 86_400;
        let print = hex::encode(sha256(&keys.bytes));
        let lines = match self.lang {
            Lang::Tr => vec![
                "OHTTP ağ geçidinin anahtar yapılandırması".into(),
                format!("KEM: {}; anahtar no: {}", keys.kem, keys.key_id),
                format!("SHA-256: {print}"),
                format!("Son geçerlilik: {} ({days} gün)", time(not_after)),
                "Parmak izini ağ geçidini işletenin ekranındakiyle karşılaştırın: yanlış anahtar, \
                 seçmenlerin isteklerini başkasına okutur."
                    .into(),
            ],
            Lang::En => vec![
                "The OHTTP gateway's key configuration".into(),
                format!("KEM: {}; key id: {}", keys.kem, keys.key_id),
                format!("SHA-256: {print}"),
                format!("Valid until: {} ({days} days)", time(not_after)),
                "Compare the fingerprint with the gateway operator's screen: a wrong key lets someone else \
                 read the voters' requests."
                    .into(),
            ],
        };
        self.say_all(lines);
        let key = self.unlock()?;
        self.confirm()?;
        let response = OhttpKeysResponse {
            v: API_VERSION,
            signed: Signed::sign(
                OhttpKeys {
                    key_configs: KeyConfigBytes(keys.bytes),
                    not_after,
                },
                &key,
            )
            .map_err(|_| "signing failed")?,
        };
        // Exactly the check a voter's device makes: what it would refuse is not written.
        verify_ohttp_keys(&response, &self.flow.trust.admin, self.flow.now())
            .map_err(|e| format!("a device would refuse this configuration: {e}"))?;
        let mut json = serde_json::to_vec_pretty(&response).map_err(|e| e.to_string())?;
        json.push(b'\n');
        write_whole(output, &json)?;
        self.terminal.say(&match self.lang {
            Lang::Tr => format!("İmzalandı: {}", output.display()),
            Lang::En => format!("Signed: {}", output.display()),
        });
        Ok(())
    }
}

/// A short text file, or standard input for `-`.
fn read_text(path: &Path) -> Result<String, String> {
    const MOST: u64 = 64 * 1024;
    let mut text = String::new();
    let read = if path == Path::new("-") {
        std::io::stdin().take(MOST).read_to_string(&mut text)
    } else {
        std::fs::File::open(path).and_then(|f| f.take(MOST).read_to_string(&mut text))
    };
    read.map_err(|e| format!("{}: {}", path.display(), e.kind()))?;
    Ok(text)
}

/// Writes `path` in one step: the gateway never sees half a file.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".new");
    let beside = PathBuf::from(beside);
    std::fs::write(&beside, bytes)
        .and_then(|()| std::fs::rename(&beside, path))
        .map_err(|e| format!("{}: {}", path.display(), e.kind()))
}

/// What `ohttp-gateway print-key-config` printed.
#[derive(Debug, PartialEq, Eq)]
struct KeyConfigText {
    kem: &'static str,
    key_id: u8,
    bytes: Vec<u8>,
}

/// Reads the gateway's output and checks that its lines agree: the configuration holds exactly one key,
/// with the named KEM and id, and has the printed SHA-256.
fn parse_key_config(text: &str) -> Result<KeyConfigText, String> {
    let field = |name: &str| {
        text.lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.trim() == name)
            .map(|(_, v)| v.trim())
            .ok_or_else(|| {
                format!("no {name:?} line; give the output of ohttp-gateway print-key-config")
            })
    };
    let bytes = hex::decode(field("key_configs")?).map_err(|_| "key_configs: not hex")?;
    if hex::encode(sha256(&bytes)) != field("sha256")? {
        return Err("the SHA-256 line does not belong to key_configs".into());
    }
    let mut configs =
        zkv_ohttp::decode_list(&bytes).map_err(|_| "key_configs: not a key configuration")?;
    let (Some(config), true) = (configs.pop(), configs.is_empty()) else {
        return Err("the configuration must hold exactly one key".into());
    };
    if config.kem.name() != field("kem")? || config.key_id.to_string() != field("key_id")? {
        return Err("the kem and key_id lines do not belong to key_configs".into());
    }
    Ok(KeyConfigText {
        kem: config.kem.name(),
        key_id: config.key_id,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zkv_ohttp::{GatewayKey, Kem, encode_list};

    fn printed(kems: &[Kem]) -> (String, Vec<u8>) {
        let configs: Vec<_> = kems
            .iter()
            .map(|k| GatewayKey::derive(*k, &[7; 32]).unwrap().config().clone())
            .collect();
        let bytes = encode_list(&configs);
        let text = format!(
            "kem: {}\nkey_id: {}\nkey_configs: {}\nsha256: {}\n",
            configs[0].kem.name(),
            configs[0].key_id,
            hex::encode(&bytes),
            hex::encode(sha256(&bytes))
        );
        (text, bytes)
    }

    #[test]
    fn the_gateways_output_must_agree_with_itself() {
        let (text, bytes) = printed(&[Kem::XWing]);
        let read = parse_key_config(&text).unwrap();
        assert_eq!((read.kem, read.bytes), ("xwing", bytes));
        for (from, to) in [
            ("kem: xwing", "kem: mlkem768"),
            ("key_id: ", "key_id: 9"),
            ("sha256: ", "sha256: 0"),
            ("key_configs: ", "key_configs: zz"),
            ("key_configs", "keys"),
        ] {
            assert!(
                parse_key_config(&text.replacen(from, to, 1)).is_err(),
                "{to}"
            );
        }
        // Two keys would let someone choose the weaker one for a device.
        let (two, _) = printed(&[Kem::XWing, Kem::MlKem768]);
        assert!(parse_key_config(&two).unwrap_err().contains("exactly one"));
    }
}
