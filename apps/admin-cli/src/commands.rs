// SPDX-License-Identifier: MIT OR Apache-2.0

//! The commands. Each one that signs does the same four things in this order: fetch, check
//! ([`crate::sign`]), show and ask for the confirmation word, then sign and send. Nothing is sent between a
//! failed check and the end of the command.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use zkv_api::API_VERSION;
use zkv_api::admin::{
    Draft, DraftList, ElectionDetail, ElectionSummaries, LOGIN_FRAGMENT, PublishElectionRequest,
    ResultFiles, SignatureGate, is_result_file_name,
};
use zkv_api::edevlet::{EligibilityRequest, EligibilityTree};
use zkv_api::images::{CandidateImage, ImageType};
use zkv_api::ohttp::{OhttpKeysResponse, verify_ohttp_keys};
use zkv_api::voting::{
    ElectionInfo, PreparationEndRequest, ResultDraft, ResultRequest, VotingRootRequest,
    VotingTreeDraft,
};
use zkv_core::ElectionId;
use zkv_core::manifest::Manifest;
use zkv_core::statement::{KeyConfigBytes, OhttpKeys, PreparationEnd, Signed};
use zkv_pq_crypto::hash::sha256;
use zkv_pq_crypto::mldsa::SigningKey;

use crate::clients::{Clients, Failure, Session, get, login, post};
use crate::sign::{self, Trust};
use crate::terminal::Terminal;
use crate::text::{Lang, clean, duration, time};
use crate::{keyfile, show};

/// Where the administration's key comes from.
pub enum KeySource {
    /// The encrypted key file; its password is asked for.
    File(PathBuf),
    /// The development key (`make keys-dev`), only with `APP_ENV=dev`.
    Dev(Arc<SigningKey>),
}

/// How long before the new end the order is signed, unless told otherwise: a voter who is just computing
/// the proof still gets through.
pub const DEFAULT_LEAD: u64 = 120;
/// Attempts to hand the order to the voting server after e-Devlet took it, and the pause between them.
const END_ATTEMPTS: u32 = 3;
const END_PAUSE: Duration = Duration::from_secs(2);
/// Bounds of a result folder: 1,024 ballots in groups of 2 are about 1,000 files.
const MAX_RESULT_FILES: usize = 4_096;
const MAX_RESULT_BYTES: u64 = 2 << 30;

const VOTING: &str = "voting-server";
const EDEVLET: &str = "e-Devlet";

/// Everything a command needs.
pub struct App<'a> {
    pub lang: Lang,
    pub trust: Trust,
    pub clients: Clients,
    pub key: KeySource,
    /// The panel's address, for the login link.
    pub panel: String,
    pub terminal: &'a mut dyn Terminal,
    /// Unix seconds.
    pub clock: Arc<dyn Fn() -> u64 + Send + Sync>,
}

/// A private folder that disappears with the command.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self, String> {
        let mut name = [0u8; 16];
        getrandom::fill(&mut name).map_err(|_| "no random numbers from the operating system")?;
        let path = std::env::temp_dir().join(format!("zkv-admin-{}", hex::encode(name)));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            builder.mode(0o700);
        }
        // Not recursive: the folder must be new, not one somebody else put there.
        builder
            .create(&path)
            .map_err(|e| format!("{}: {}", path.display(), e.kind()))?;
        Ok(Self(path))
    }

    /// Writes `name` (`file` or `folder/file`) into the folder.
    fn write(&self, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let path = self.0.join(name);
        let said = |e: std::io::Error| format!("{}: {}", path.display(), e.kind());
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(said)?;
        }
        std::fs::write(&path, bytes).map_err(said)?;
        Ok(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn signing_failed(_: impl Sized) -> String {
    "signing failed".into()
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

    fn now(&self) -> u64 {
        (self.clock)()
    }

    /// The administration's key. It must be the one the services trust: anything else would be refused by
    /// all of them, and is a mix-up of files here.
    fn unlock(&mut self) -> Result<Arc<SigningKey>, String> {
        let key = match &self.key {
            KeySource::Dev(key) => Arc::clone(key),
            KeySource::File(path) => {
                let prompt = match self.lang {
                    Lang::Tr => format!("{} parolası: ", path.display()),
                    Lang::En => format!("Password of {}: ", path.display()),
                };
                let password = self.terminal.password(&prompt)?;
                Arc::new(keyfile::open(path, &password)?)
            }
        };
        if key.public_key() != &self.trust.admin {
            return Err(self
                .lang
                .pick(
                    "bu anahtar, ayarlardaki yönetim anahtarı (ADMIN_MLDSA_PUBLIC_KEY_FILE) değil",
                    "this key is not the administration key of the settings (ADMIN_MLDSA_PUBLIC_KEY_FILE)",
                )
                .into());
        }
        Ok(key)
    }

    fn confirm(&mut self) -> Result<(), String> {
        self.terminal
            .confirm(self.lang, self.lang.confirmation_word())
    }

    /// `login`: a link that opens the panel once.
    pub async fn login(&mut self) -> Result<(), String> {
        let key = self.unlock()?;
        let login = login(&self.clients.admin_api, &key)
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
        let session = Session::open(&self.clients.admin_api, &key)
            .await
            .map_err(Failure::into_text)?;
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
            waiting.push((d.name, what, "election", d.election_id));
        }
        for e in elections.elections {
            for (gate, what, command) in [
                (
                    e.gates.voting_root,
                    self.lang.pick("oylama kökü", "voting root"),
                    "voting-root",
                ),
                (e.gates.result, self.lang.pick("sonuç", "result"), "result"),
            ] {
                if gate == SignatureGate::Waiting {
                    waiting.push((e.name.clone(), what, command, e.election_id));
                }
            }
        }
        if waiting.is_empty() {
            self.say(
                "İmza bekleyen bir şey yok.",
                "Nothing waits for a signature.",
            );
        }
        for (name, what, command, id) in waiting {
            self.terminal.say(&format!("{} — {what}", clean(&name)));
            self.terminal
                .say(&format!("  admin-cli sign {command} {}", id.to_hex()));
        }
        Ok(())
    }

    /// `sign election`: the draft becomes the election's manifest. It goes to e-Devlet first (which will
    /// build the list of eligible voters), then, with the pictures, to the voting server.
    pub async fn sign_election(&mut self, id: &ElectionId) -> Result<(), String> {
        let key = self.unlock()?;
        let session = Session::open(&self.clients.admin_api, &key)
            .await
            .map_err(Failure::into_text)?;
        let draft = session
            .get::<Draft>(&format!("/v1/admin/drafts/{}", id.to_hex()))
            .await;
        session.close().await;
        let draft = draft.map_err(Failure::into_text)?;
        sign::check_draft(&draft, id, &self.trust, self.now())?;

        self.say_all(show::manifest(self.lang, &draft.manifest, &draft.images));
        // The signature covers the pictures by their hashes: here they can be looked at first.
        let scratch = Scratch::new()?;
        self.show_pictures(&scratch, &draft.images)?;
        self.say(
            "Yayımlanan bildirge değiştirilemez ve geri alınamaz.",
            "A published manifest cannot be changed or taken back.",
        );
        self.confirm()?;
        drop(scratch);

        let manifest = draft.manifest.sign(&key).map_err(|e| e.to_string())?;
        self.send(
            EDEVLET,
            "/v1/elections",
            &EligibilityRequest {
                v: API_VERSION,
                manifest: manifest.clone(),
            },
        )
        .await?;
        let sent = self
            .send(
                VOTING,
                "/v1/elections",
                &PublishElectionRequest {
                    v: API_VERSION,
                    manifest,
                    images: draft.images,
                },
            )
            .await;
        if let Err(e) = sent {
            self.say(
                "e-Devlet bildirgeyi aldı, oylama sunucusu almadı. Aynı komutu yeniden çalıştırın.",
                "e-Devlet took the manifest, the voting server did not. Run the same command again.",
            );
            return Err(e);
        }
        self.say(
            "Bildirge imzalandı ve yayımlandı.",
            "The manifest is signed and published.",
        );
        Ok(())
    }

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

    /// `sign preparation-end`: the preparation ends at `at`, or [`DEFAULT_LEAD`] seconds from now. e-Devlet
    /// first (no new permits), then the voting server (no new commitments).
    pub async fn sign_preparation_end(
        &mut self,
        id: &ElectionId,
        at: Option<u64>,
    ) -> Result<(), String> {
        let key = self.unlock()?;
        let info = self.election(id).await?;
        let manifest = sign::check_published(&info, id, &self.trust)?.clone();
        let session = Session::open(&self.clients.admin_api, &key)
            .await
            .map_err(Failure::into_text)?;
        let detail = session
            .get::<ElectionDetail>(&format!("/v1/admin/elections/{}", id.to_hex()))
            .await;
        session.close().await;
        let detail = detail.map_err(Failure::into_text)?;

        let now = self.now();
        let s = manifest.schedule;
        if now < s.preparation_start || now >= s.preparation_end {
            return Err(self
                .lang
                .pick(
                    "hazırlık evresi şu an sürmüyor; yalnızca süren hazırlık bitirilebilir",
                    "the preparation is not running now; only a running one can be ended",
                )
                .into());
        }
        let order = PreparationEnd {
            election_id: *id,
            ends_at: at.unwrap_or(now + DEFAULT_LEAD),
        };
        if let Some(earlier) = &info.preparation_end
            && earlier.statement != order
        {
            return Err(match self.lang {
                Lang::Tr => format!(
                    "hazırlık için daha önce {} bitişi imzalanmış; değiştirilemez",
                    time(earlier.statement.ends_at)
                ),
                Lang::En => format!(
                    "the end {} was signed before; it cannot be changed",
                    time(earlier.statement.ends_at)
                ),
            });
        }
        if order.ends_at <= now || !order.check(&manifest) {
            return Err(self
                .lang
                .pick(
                    "yeni bitiş şimdiden sonra ve ilan edilen bitişten önce olmalı",
                    "the new end must be after now and before the announced end",
                )
                .into());
        }

        let eligible = u64::from(detail.eligible.unwrap_or(0));
        let prepared = detail.commitments.accepted;
        let missing = eligible.saturating_sub(prepared);
        let n = |n: u64| show::count(self.lang, n);
        let lines = match self.lang {
            Lang::Tr => vec![
                format!("Oylama: {}", clean(&manifest.name)),
                format!("Kimlik: {}", id.to_hex()),
                format!("İlan edilen hazırlık bitişi: {}", time(s.preparation_end)),
                format!(
                    "Yeni bitiş: {} ({} sonra)",
                    time(order.ends_at),
                    duration(self.lang, order.ends_at - now)
                ),
                format!("Oylama yine {} saatinde başlar.", time(s.voting_start)),
                format!("Uygun seçmen: {}; hazırlanan: {}", n(eligible), n(prepared)),
                format!(
                    "DİKKAT: yeni bitişe kadar hazırlanmayan seçmenler (şu an {}) bu oylamada oy VEREMEZ.",
                    n(missing)
                ),
                "Bu karar geri alınamaz ve herkes görür.".into(),
            ],
            Lang::En => vec![
                format!("Election: {}", clean(&manifest.name)),
                format!("Id: {}", id.to_hex()),
                format!(
                    "Announced end of the preparation: {}",
                    time(s.preparation_end)
                ),
                format!(
                    "New end: {} (in {})",
                    time(order.ends_at),
                    duration(self.lang, order.ends_at - now)
                ),
                format!("Voting still starts at {}.", time(s.voting_start)),
                format!(
                    "Eligible voters: {}; prepared: {}",
                    n(eligible),
                    n(prepared)
                ),
                format!(
                    "WARNING: voters who are not prepared by then ({} now) CANNOT vote in this election.",
                    n(missing)
                ),
                "This cannot be taken back, and everyone sees it.".into(),
            ],
        };
        self.say_all(lines);
        self.confirm()?;

        let ends_at = order.ends_at;
        let end = Signed::sign(order, &key).map_err(signing_failed)?;
        let request = PreparationEndRequest {
            v: API_VERSION,
            end,
        };
        let path = format!("/v1/elections/{}/preparation-end", id.to_hex());
        self.send(EDEVLET, &path, &request).await?;
        let mut sent = Ok(());
        for attempt in 0..END_ATTEMPTS {
            if attempt > 0 {
                tokio::time::sleep(END_PAUSE).await;
            }
            sent = self.send_once(VOTING, &path, &request).await;
            if !matches!(sent, Err(Failure::Unreachable(_))) {
                break;
            }
        }
        if let Err(e) = sent {
            // e-Devlet gives no permits after `ends_at`; the voting server still goes by the announced
            // time. The same order (same time) is accepted again by both.
            self.say(
                "e-Devlet yeni bitişi aldı, oylama sunucusu almadı. Yeniden deneyin:",
                "e-Devlet took the new end, the voting server did not. Try again:",
            );
            self.terminal.say(&format!(
                "  admin-cli sign preparation-end {} --at {ends_at}",
                id.to_hex()
            ));
            return Err(e.into_text());
        }
        self.say(
            "Hazırlığın yeni bitişi imzalandı ve iki servise iletildi.",
            "The new end of the preparation is signed and sent to both services.",
        );
        Ok(())
    }

    /// `sign voting-root`: the frozen list of prepared voters. Asks no session of the admin API: what is
    /// signed is public.
    pub async fn sign_voting_root(&mut self, id: &ElectionId) -> Result<(), String> {
        let info = self.election(id).await?;
        let manifest = sign::check_published(&info, id, &self.trust)?.clone();
        let draft: VotingTreeDraft = get(
            &self.clients.voting,
            VOTING,
            &format!("/v1/elections/{}/voting-tree/draft", id.to_hex()),
        )
        .await
        .map_err(Failure::into_text)?;
        sign::check_voting_root(&draft, id, manifest.tree_depth, &self.trust.e_devlet)?;
        let eligible = self.eligible(id, &manifest).await?;
        let prepared = draft.root.leaf_count;
        if prepared > eligible {
            return Err("the voting tree has more leaves than there are eligible voters".into());
        }

        let n = |n: u32| show::count(self.lang, n.into());
        let root = draft.root.root.to_hex();
        let lines = match self.lang {
            Lang::Tr => vec![
                format!("Oylama: {}", clean(&manifest.name)),
                format!("Kimlik: {}", id.to_hex()),
                format!(
                    "Hazırlanan seçmen: {} / {} uygun seçmen",
                    n(prepared),
                    n(eligible)
                ),
                format!("Oylama kökü: {root}"),
                "Denetlendi: her yaprakta e-Devlet'in izni var, tekrar yok, kök yapraklardan yeniden \
                 hesaplandı."
                    .into(),
                format!(
                    "İmzadan sonra yalnızca bu seçmenler oy verebilir. Oylama: {} – {}",
                    time(manifest.schedule.voting_start),
                    time(manifest.schedule.voting_end)
                ),
            ],
            Lang::En => vec![
                format!("Election: {}", clean(&manifest.name)),
                format!("Id: {}", id.to_hex()),
                format!(
                    "Prepared voters: {} of {} eligible",
                    n(prepared),
                    n(eligible)
                ),
                format!("Voting root: {root}"),
                "Checked: every leaf carries e-Devlet's permit, none is repeated, the root was recomputed \
                 from the leaves."
                    .into(),
                format!(
                    "After the signature only these voters can vote. Voting: {} – {}",
                    time(manifest.schedule.voting_start),
                    time(manifest.schedule.voting_end)
                ),
            ],
        };
        self.say_all(lines);
        let key = self.unlock()?;
        self.confirm()?;
        let root = Signed::sign(draft.root, &key).map_err(signing_failed)?;
        self.send(
            VOTING,
            &format!("/v1/elections/{}/voting-root", id.to_hex()),
            &VotingRootRequest {
                v: API_VERSION,
                root,
            },
        )
        .await?;
        self.say(
            "Oylama kökü imzalandı; oylama ilan edilen saatte başlar.",
            "The voting root is signed; voting starts at the announced time.",
        );
        Ok(())
    }

    /// `sign result`: downloads the aggregator's folder, verifies every proof in it on this computer,
    /// compares the draft with what it shows, and only then asks for the signature.
    pub async fn sign_result(&mut self, id: &ElectionId) -> Result<(), String> {
        let key = self.unlock()?;
        let info = self.election(id).await?;
        let manifest = sign::check_published(&info, id, &self.trust)?.clone();
        let draft: ResultDraft = get(
            &self.clients.voting,
            VOTING,
            &format!("/v1/elections/{}/result/draft", id.to_hex()),
        )
        .await
        .map_err(Failure::into_text)?;
        let eligible = self.eligible(id, &manifest).await?;

        self.say(
            "Sonuç klasörü indiriliyor ve bu bilgisayarda doğrulanıyor…",
            "Downloading the result folder and verifying it on this computer…",
        );
        let folder = Scratch::new()?;
        let session = Session::open(&self.clients.admin_api, &key)
            .await
            .map_err(Failure::into_text)?;
        let downloaded = download(&session, id, &folder).await;
        session.close().await;
        downloaded?;
        let (path, checked_manifest, result) =
            (folder.0.clone(), manifest.clone(), draft.result.clone());
        let lines = tokio::task::spawn_blocking(move || {
            sign::check_result(&path, &checked_manifest, &result, eligible)
        })
        .await
        .map_err(|_| "the verification stopped")??;
        drop(folder);

        self.say_all(lines.iter().map(|l| format!("  {}", clean(l))).collect());
        self.say_all(show::result(self.lang, &manifest, &draft.result));
        self.say(
            "İmzalanan sonuç zincire ve Arweave'e yazılır; geri alınamaz.",
            "The signed result is written to the chain and to Arweave; it cannot be taken back.",
        );
        self.confirm()?;
        let result = Signed::sign(draft.result, &key).map_err(signing_failed)?;
        self.send(
            VOTING,
            &format!("/v1/elections/{}/result", id.to_hex()),
            &ResultRequest {
                v: API_VERSION,
                result,
            },
        )
        .await?;
        self.say(
            "Sonuç imzalandı; yayımlanıyor.",
            "The result is signed and being published.",
        );
        Ok(())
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
        let not_after = self.now() + u64::from(days) * 86_400;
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
            .map_err(signing_failed)?,
        };
        // Exactly the check a voter's device makes: what it would refuse is not written.
        verify_ohttp_keys(&response, &self.trust.admin, self.now())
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

    async fn election(&self, id: &ElectionId) -> Result<ElectionInfo, String> {
        get(
            &self.clients.voting,
            VOTING,
            &format!("/v1/elections/{}", id.to_hex()),
        )
        .await
        .map_err(Failure::into_text)
    }

    /// The number of eligible voters, from e-Devlet's signed and published list.
    async fn eligible(&self, id: &ElectionId, manifest: &Manifest) -> Result<u32, String> {
        let tree: EligibilityTree = get(
            &self.clients.e_devlet_anonymous,
            EDEVLET,
            &format!("/v1/elections/{}/eligibility", id.to_hex()),
        )
        .await
        .map_err(Failure::into_text)?;
        sign::check_eligibility(&tree, id, manifest.tree_depth, &self.trust.e_devlet)
    }

    async fn send_once(&self, who: &str, path: &str, body: &impl Serialize) -> Result<(), Failure> {
        let client = match who {
            EDEVLET => &self.clients.e_devlet,
            _ => &self.clients.voting,
        };
        post(client, who, path, body).await.map(|_| ())
    }

    async fn send(&self, who: &str, path: &str, body: &impl Serialize) -> Result<(), String> {
        self.send_once(who, path, body)
            .await
            .map_err(Failure::into_text)
    }
}

/// Downloads the result folder of `id`. Names and sizes are the server's claims: names outside the folder
/// are refused, and so is a folder that is larger than any election's.
async fn download(session: &Session, id: &ElectionId, to: &Scratch) -> Result<(), String> {
    let base = format!("/v1/admin/elections/{}/result-files", id.to_hex());
    let list: ResultFiles = session.get(&base).await.map_err(Failure::into_text)?;
    if list.files.len() > MAX_RESULT_FILES {
        return Err("the result folder has too many files".into());
    }
    let mut total = 0u64;
    for file in &list.files {
        if !is_result_file_name(&file.name) {
            return Err(format!("not a result file: {}", clean(&file.name)));
        }
        let bytes = session
            .get_bytes(&format!("{base}/{}", file.name))
            .await
            .map_err(Failure::into_text)?;
        total += bytes.len() as u64;
        if total > MAX_RESULT_BYTES {
            return Err("the result folder is too large".into());
        }
        to.write(&file.name, &bytes)?;
    }
    Ok(())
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

    #[test]
    fn a_scratch_folder_is_private_and_goes_away() {
        let scratch = Scratch::new().unwrap();
        let path = scratch.write("groups/group-0.bin", b"x").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"x");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&scratch.0).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        let folder = scratch.0.clone();
        drop(scratch);
        assert!(!folder.exists());
    }
}
