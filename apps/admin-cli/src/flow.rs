// SPDX-License-Identifier: MIT OR Apache-2.0

//! The four signatures of an election, each in two steps. The terminal commands ([`crate::commands`]) and
//! the panel ([`crate::panel`]) both use exactly this code, so there is one place that checks.
//!
//! 1. **Prepare** ([`Flow::election`], [`Flow::preparation_end`], [`Flow::voting_root`], [`Flow::result`]):
//!    fetch what is to be signed, check it ([`crate::sign`]) and describe it. The outcome is a [`Prepared`]:
//!    the content itself together with the lines that show it. Needs no key.
//! 2. **Sign and send** ([`Flow::sign_and_send`]): signs the content inside the [`Prepared`] and hands it to
//!    the services. Nothing is fetched again and nothing can be exchanged in between: what was shown is what
//!    is signed, whatever a server answers meanwhile.
//!
//! [`Prepared`] has no public content field and no constructor outside this module, so nobody can sign
//! something that did not pass the checks.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use zkv_api::API_VERSION;
use zkv_api::admin::{
    Draft, ElectionDetail, PublishElectionRequest, ResultFiles, is_result_file_name,
};
use zkv_api::edevlet::{EligibilityRequest, EligibilityTree};
use zkv_api::images::CandidateImage;
use zkv_api::voting::{
    ElectionInfo, PreparationEndRequest, ResultDraft, ResultRequest, VotingRootRequest,
    VotingTreeDraft,
};
use zkv_api::wide;
use zkv_core::ElectionId;
use zkv_core::manifest::{Manifest, ProofProfile};
use zkv_core::statement::{ElectionResult, PreparationEnd, Signed, VotingRoot};
use zkv_pq_crypto::mldsa::SigningKey;

use crate::clients::{Clients, Failure, Session, get, post};
use crate::show::{self, Line};
use crate::sign::{self, AnyResult, Trust};
use crate::text::{Lang, clean, duration, time};

/// The current time in Unix seconds. Injected, so that tests can let things run out.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// How long before the new end the order is signed, unless told otherwise: a voter who is just computing
/// the proof still gets through.
pub const DEFAULT_LEAD: u64 = 120;
/// Attempts to hand the order to the voting server after e-Devlet took it, and the pause between them.
const END_ATTEMPTS: u32 = 3;
const END_PAUSE: Duration = Duration::from_secs(2);
/// Bounds of a result folder. 1,024 ballots in groups of 2 are about 2,050 proof files and, for the full
/// recount, 1,024 ballot items: ~3,100 files. Bytes: ~0.41 GB for 1,024 BabyBear⁸ ballots (~403 KB each, measured;
/// docs/proof-profiles.md), less for BabyBear⁴ with its aggregation.
const MAX_RESULT_FILES: usize = 8_192;
const MAX_RESULT_BYTES: u64 = 2 << 30;

const VOTING: &str = "voting-server";
const EDEVLET: &str = "e-Devlet";

/// What the administration signs for an election.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// The manifest: the draft becomes a published election.
    Election,
    /// The order that ends the preparation before its announced time.
    PreparationEnd,
    /// The frozen list of prepared voters.
    VotingRoot,
    Result,
}

impl Kind {
    /// The word of the command line and of the panel's addresses.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Election => "election",
            Self::PreparationEnd => "preparation-end",
            Self::VotingRoot => "voting-root",
            Self::Result => "result",
        }
    }

    /// The kind [`Kind::as_str`] names.
    pub fn parse(s: &str) -> Option<Self> {
        [
            Self::Election,
            Self::PreparationEnd,
            Self::VotingRoot,
            Self::Result,
        ]
        .into_iter()
        .find(|k| k.as_str() == s)
    }
}

/// The content that will be signed, exactly. A BabyBear⁸ election's root and result are their own statements,
/// signed under their own domains (docs/decisions.md, "Faz 11b").
enum Content {
    /// Boxed: a manifest with its pictures is far larger than the others.
    Election(Box<Draft>),
    PreparationEnd(PreparationEnd),
    VotingRoot(VotingRoot),
    WideVotingRoot(zkv_core::statement::wide::VotingRoot),
    Result(ElectionResult),
    WideResult(zkv_core::statement::wide::ElectionResult),
}

/// Checked content that waits for the administration's decision, with the lines that show it.
pub struct Prepared {
    election_id: ElectionId,
    name: String,
    lines: Vec<Line>,
    content: Content,
}

impl Prepared {
    pub fn kind(&self) -> Kind {
        match self.content {
            Content::Election(_) => Kind::Election,
            Content::PreparationEnd(_) => Kind::PreparationEnd,
            Content::VotingRoot(_) | Content::WideVotingRoot(_) => Kind::VotingRoot,
            Content::Result(_) | Content::WideResult(_) => Kind::Result,
        }
    }

    pub fn election_id(&self) -> &ElectionId {
        &self.election_id
    }

    /// The election's name, safe to print.
    pub fn name(&self) -> String {
        clean(&self.name)
    }

    /// Everything the administration must see before it decides.
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// The candidates' pictures that the manifest's signature covers by their digests; empty for the other
    /// kinds.
    pub fn images(&self) -> &[CandidateImage] {
        match &self.content {
            Content::Election(draft) => &draft.images,
            _ => &[],
        }
    }

    /// The name of candidate `number` of a manifest, cleaned for showing; empty for the other kinds.
    pub fn candidate(&self, number: u32) -> String {
        match &self.content {
            Content::Election(draft) => {
                let mut all = draft.manifest.candidates.iter();
                all.find(|c| c.number == number)
                    .map_or_else(String::new, |c| clean(&c.name))
            }
            _ => String::new(),
        }
    }

    /// The last second at which signing still makes sense; `None` if time does not matter. A manifest must
    /// be out before its registration cutoff, an early end must lie in the future.
    pub fn deadline(&self) -> Option<u64> {
        match &self.content {
            Content::Election(draft) => Some(draft.manifest.schedule.registration_cutoff - 1),
            Content::PreparationEnd(order) => Some(order.ends_at - 1),
            Content::VotingRoot(_)
            | Content::WideVotingRoot(_)
            | Content::Result(_)
            | Content::WideResult(_) => None,
        }
    }
}

/// Where the preparation of a result stands: it downloads and verifies for a while.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum Progress {
    /// Fetching and checking what is small.
    Checking,
    Downloading {
        done: usize,
        files: usize,
    },
    /// Verifying the downloaded proofs. `last` is the verifier's latest line.
    Verifying {
        last: Option<String>,
    },
}

/// Gets every [`Progress`]. Called from async code and from the verifying thread.
pub type OnProgress = Arc<dyn Fn(Progress) + Send + Sync>;

/// The content was not signed, or not every service has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotSent {
    pub text: String,
    /// e-Devlet took the signed content, the voting server did not: the same signature has to be given once
    /// more.
    pub half: bool,
    /// For an early end: the time that has to be signed again. e-Devlet refuses another one.
    pub retry_at: Option<u64>,
}

impl NotSent {
    fn whole(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            half: false,
            retry_at: None,
        }
    }
}

/// A private folder that disappears with its value.
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    pub(crate) fn new() -> Result<Self, String> {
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
    pub(crate) fn write(&self, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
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

/// What the two steps need: this computer's own trust anchors, the services and the clock.
#[derive(Clone)]
pub struct Flow {
    pub trust: Trust,
    pub clients: Clients,
    pub clock: Clock,
}

impl Flow {
    pub fn now(&self) -> u64 {
        (self.clock)()
    }

    /// Prepares the manifest of the draft `id`.
    pub async fn election(
        &self,
        lang: Lang,
        session: &Session,
        id: &ElectionId,
    ) -> Result<Prepared, String> {
        let draft: Draft = session
            .get(&format!("/v1/admin/drafts/{}", id.to_hex()))
            .await
            .map_err(Failure::into_text)?;
        sign::check_draft(&draft, id, &self.trust, self.now())?;
        let mut lines = show::manifest(lang, &draft.manifest, &draft.images);
        lines.push(Line::warning(lang.pick(
            "Yayımlanan bildirge değiştirilemez ve geri alınamaz.",
            "A published manifest cannot be changed or taken back.",
        )));
        Ok(Prepared {
            election_id: *id,
            name: draft.manifest.name.clone(),
            lines,
            content: Content::Election(Box::new(draft)),
        })
    }

    /// Prepares the order that ends the preparation at `at`, or [`DEFAULT_LEAD`] seconds from now.
    pub async fn preparation_end(
        &self,
        lang: Lang,
        session: &Session,
        id: &ElectionId,
        at: Option<u64>,
    ) -> Result<Prepared, String> {
        let info = self.published(id).await?;
        let manifest = sign::check_published(&info, id, &self.trust)?.clone();
        let detail: ElectionDetail = session
            .get(&format!("/v1/admin/elections/{}", id.to_hex()))
            .await
            .map_err(Failure::into_text)?;

        let now = self.now();
        let s = manifest.schedule;
        if now < s.preparation_start || now >= s.preparation_end {
            return Err(lang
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
            let earlier = time(earlier.statement.ends_at);
            return Err(match lang {
                Lang::Tr => {
                    format!("hazırlık için daha önce {earlier} bitişi imzalanmış; değiştirilemez")
                }
                Lang::En => {
                    format!("the end {earlier} was signed before; it cannot be changed")
                }
            });
        }
        if order.ends_at <= now || !order.check(&manifest) {
            return Err(lang
                .pick(
                    "yeni bitiş şimdiden sonra ve ilan edilen bitişten önce olmalı",
                    "the new end must be after now and before the announced end",
                )
                .into());
        }

        let eligible = u64::from(detail.eligible.unwrap_or(0));
        let prepared = detail.commitments.accepted;
        let missing = show::count(lang, eligible.saturating_sub(prepared));
        let n = |n: u64| show::count(lang, n);
        let lead = duration(lang, order.ends_at - now);
        let voting_start = time(s.voting_start);
        let lines = vec![
            Line::field(lang.pick("Oylama", "Election"), clean(&manifest.name)),
            Line::field(lang.pick("Kimlik", "Id"), id.to_hex()),
            Line::field(
                lang.pick(
                    "İlan edilen hazırlık bitişi",
                    "Announced end of the preparation",
                ),
                time(s.preparation_end),
            ),
            Line::field(
                lang.pick("Yeni bitiş", "New end"),
                match lang {
                    Lang::Tr => format!("{} ({lead} sonra)", time(order.ends_at)),
                    Lang::En => format!("{} (in {lead})", time(order.ends_at)),
                },
            ),
            Line::text(match lang {
                Lang::Tr => format!("Oylama yine {voting_start} saatinde başlar."),
                Lang::En => format!("Voting still starts at {voting_start}."),
            }),
            Line::text(match lang {
                Lang::Tr => format!("Uygun seçmen: {}; hazırlanan: {}", n(eligible), n(prepared)),
                Lang::En => format!(
                    "Eligible voters: {}; prepared: {}",
                    n(eligible),
                    n(prepared)
                ),
            }),
            Line::warning(match lang {
                Lang::Tr => format!(
                    "DİKKAT: yeni bitişe kadar hazırlanmayan seçmenler (şu an {missing}) bu oylamada oy \
                     VEREMEZ."
                ),
                Lang::En => format!(
                    "WARNING: voters who are not prepared by then ({missing} now) CANNOT vote in this \
                     election."
                ),
            }),
            Line::warning(lang.pick(
                "Bu karar geri alınamaz ve herkes görür.",
                "This cannot be taken back, and everyone sees it.",
            )),
        ];
        Ok(Prepared {
            election_id: *id,
            name: manifest.name,
            lines,
            content: Content::PreparationEnd(order),
        })
    }

    /// Prepares the root of the frozen list of prepared voters. Asks no session of the admin API: what is
    /// signed is public.
    pub async fn voting_root(&self, lang: Lang, id: &ElectionId) -> Result<Prepared, String> {
        let info = self.published(id).await?;
        let manifest = sign::check_published(&info, id, &self.trust)?.clone();
        let path = format!("/v1/elections/{}/voting-tree/draft", id.to_hex());
        // The draft of the election's proof profile (the manifest says which); the other profile's does not
        // parse.
        let (prepared, root_hex, content) = if is_wide(&manifest) {
            let draft: wide::VotingTreeDraft = get(&self.clients.voting, VOTING, &path)
                .await
                .map_err(Failure::into_text)?;
            sign::check_voting_root_wide(&draft, id, manifest.tree_depth, &self.trust.e_devlet)?;
            let hex = draft.root.root.to_hex();
            (
                draft.root.leaf_count,
                hex,
                Content::WideVotingRoot(draft.root),
            )
        } else {
            let draft: VotingTreeDraft = get(&self.clients.voting, VOTING, &path)
                .await
                .map_err(Failure::into_text)?;
            sign::check_voting_root(&draft, id, manifest.tree_depth, &self.trust.e_devlet)?;
            let hex = draft.root.root.to_hex();
            (draft.root.leaf_count, hex, Content::VotingRoot(draft.root))
        };
        let eligible = self.eligible(id, &manifest).await?;
        if prepared > eligible {
            return Err("the voting tree has more leaves than there are eligible voters".into());
        }

        let (n, of) = (
            show::count(lang, prepared.into()),
            show::count(lang, eligible.into()),
        );
        let (start, end) = (
            time(manifest.schedule.voting_start),
            time(manifest.schedule.voting_end),
        );
        let lines = vec![
            Line::field(lang.pick("Oylama", "Election"), clean(&manifest.name)),
            Line::field(lang.pick("Kimlik", "Id"), id.to_hex()),
            Line::field(
                lang.pick("Hazırlanan seçmen", "Prepared voters"),
                match lang {
                    Lang::Tr => format!("{n} / {of} uygun seçmen"),
                    Lang::En => format!("{n} of {of} eligible"),
                },
            ),
            Line::field(
                lang.pick("İspat profili", "Proof profile"),
                manifest.proof_profile.name(),
            ),
            Line::field(lang.pick("Oylama kökü", "Voting root"), root_hex),
            Line::check(lang.pick(
                "Denetlendi: her yaprakta e-Devlet'in izni var, tekrar yok, kök yapraklardan yeniden \
                 hesaplandı.",
                "Checked: every leaf carries e-Devlet's permit, none is repeated, the root was recomputed \
                 from the leaves.",
            )),
            Line::warning(match lang {
                Lang::Tr => format!(
                    "İmzadan sonra yalnızca bu seçmenler oy verebilir. Oylama: {start} – {end}"
                ),
                Lang::En => format!(
                    "After the signature only these voters can vote. Voting: {start} – {end}"
                ),
            }),
        ];
        Ok(Prepared {
            election_id: *id,
            name: manifest.name,
            lines,
            content,
        })
    }

    /// Prepares the result: downloads the aggregator's folder, verifies every proof in it on this computer
    /// (every ballot's own proof too: the full recount, in both profiles) and compares the draft with what it
    /// shows.
    pub async fn result(
        &self,
        lang: Lang,
        session: &Session,
        id: &ElectionId,
        on_progress: OnProgress,
    ) -> Result<Prepared, String> {
        let info = self.published(id).await?;
        let manifest = sign::check_published(&info, id, &self.trust)?.clone();
        let path = format!("/v1/elections/{}/result/draft", id.to_hex());
        let draft = if is_wide(&manifest) {
            let draft: wide::ResultDraft = get(&self.clients.voting, VOTING, &path)
                .await
                .map_err(Failure::into_text)?;
            AnyResult::Wide(draft.result)
        } else {
            let draft: ResultDraft = get(&self.clients.voting, VOTING, &path)
                .await
                .map_err(Failure::into_text)?;
            AnyResult::Narrow(draft.result)
        };
        let eligible = self.eligible(id, &manifest).await?;

        let folder = Scratch::new()?;
        download(session, id, &folder, &on_progress).await?;
        on_progress(Progress::Verifying { last: None });
        let (checked_manifest, result) = (manifest.clone(), draft.clone());
        // CPU work of seconds, off the async threads. The folder goes with it and is removed at its end,
        // also if nobody waits for the outcome any more.
        let checks = tokio::task::spawn_blocking(move || {
            sign::check_result(&folder.0, &checked_manifest, &result, eligible, &mut |l| {
                on_progress(Progress::Verifying {
                    last: Some(clean(l)),
                });
            })
        })
        .await
        .map_err(|_| "the verification stopped")??;

        let mut lines = show::result(lang, &manifest, &draft);
        lines.push(Line::heading(
            lang.pick("Bu bilgisayarda doğrulandı", "Verified on this computer"),
        ));
        lines.extend(checks.iter().map(|l| Line::check(clean(l)).under(1)));
        lines.push(Line::warning(lang.pick(
            "İmzalanan sonuç zincire ve Arweave'e yazılır; geri alınamaz.",
            "The signed result is written to the chain and to Arweave; it cannot be taken back.",
        )));
        let content = match draft {
            AnyResult::Narrow(r) => Content::Result(r),
            AnyResult::Wide(r) => Content::WideResult(r),
        };
        Ok(Prepared {
            election_id: *id,
            name: manifest.name,
            lines,
            content,
        })
    }

    /// Signs the content of `prepared` and sends it. The caller has the administration's confirmation for
    /// exactly these lines.
    ///
    /// A manifest and an early end go to e-Devlet first, then to the voting server. If the second does not
    /// answer, [`NotSent::half`] says so; giving the same signature again finishes the work, because both
    /// services accept what they already have.
    pub async fn sign_and_send(&self, prepared: Prepared, key: &SigningKey) -> Result<(), NotSent> {
        let late = prepared.deadline().is_some_and(|d| self.now() > d);
        if late {
            return Err(NotSent::whole(
                "too late: the time this content names has passed; nothing was signed",
            ));
        }
        let failed = |_| NotSent::whole("signing failed");
        let refused = |e: Failure| NotSent::whole(e.into_text());
        let election = format!("/v1/elections/{}", prepared.election_id.to_hex());
        match prepared.content {
            Content::Election(draft) => {
                let Draft {
                    manifest, images, ..
                } = *draft;
                let manifest = manifest
                    .sign(key)
                    .map_err(|e| NotSent::whole(e.to_string()))?;
                let request = EligibilityRequest {
                    v: API_VERSION,
                    manifest: manifest.clone(),
                };
                self.to_edevlet("/v1/elections", &request)
                    .await
                    .map_err(refused)?;
                let request = PublishElectionRequest {
                    v: API_VERSION,
                    manifest,
                    images,
                };
                self.to_voting("/v1/elections", &request)
                    .await
                    .map_err(|e| NotSent {
                        text: e.into_text(),
                        half: true,
                        retry_at: None,
                    })
            }
            Content::PreparationEnd(order) => {
                let ends_at = order.ends_at;
                let request = PreparationEndRequest {
                    v: API_VERSION,
                    end: Signed::sign(order, key).map_err(failed)?,
                };
                let path = format!("{election}/preparation-end");
                self.to_edevlet(&path, &request).await.map_err(refused)?;
                let mut sent = Ok(());
                for attempt in 0..END_ATTEMPTS {
                    if attempt > 0 {
                        tokio::time::sleep(END_PAUSE).await;
                    }
                    sent = self.to_voting(&path, &request).await;
                    if !matches!(sent, Err(Failure::Unreachable(_))) {
                        break;
                    }
                }
                // e-Devlet gives no permits after `ends_at`; until the voting server has the order too, it
                // goes by the announced time.
                sent.map_err(|e| NotSent {
                    text: e.into_text(),
                    half: true,
                    retry_at: Some(ends_at),
                })
            }
            Content::VotingRoot(root) => {
                let request = VotingRootRequest {
                    v: API_VERSION,
                    root: Signed::sign(root, key).map_err(failed)?,
                };
                self.to_voting(&format!("{election}/voting-root"), &request)
                    .await
                    .map_err(refused)
            }
            Content::WideVotingRoot(root) => {
                let request = wide::VotingRootRequest {
                    v: API_VERSION,
                    root: Signed::sign(root, key).map_err(failed)?,
                };
                self.to_voting(&format!("{election}/voting-root"), &request)
                    .await
                    .map_err(refused)
            }
            Content::Result(result) => {
                let request = ResultRequest {
                    v: API_VERSION,
                    result: Signed::sign(result, key).map_err(failed)?,
                };
                self.to_voting(&format!("{election}/result"), &request)
                    .await
                    .map_err(refused)
            }
            Content::WideResult(result) => {
                let request = wide::ResultRequest {
                    v: API_VERSION,
                    result: Signed::sign(result, key).map_err(failed)?,
                };
                self.to_voting(&format!("{election}/result"), &request)
                    .await
                    .map_err(refused)
            }
        }
    }

    /// The published election `id`, as the voting server gives it to everyone.
    async fn published(&self, id: &ElectionId) -> Result<ElectionInfo, String> {
        get(
            &self.clients.voting,
            VOTING,
            &format!("/v1/elections/{}", id.to_hex()),
        )
        .await
        .map_err(Failure::into_text)
    }

    /// The number of eligible voters, from e-Devlet's signed and published list (of the election's profile).
    async fn eligible(&self, id: &ElectionId, manifest: &Manifest) -> Result<u32, String> {
        let path = format!("/v1/elections/{}/eligibility", id.to_hex());
        let anonymous = &self.clients.e_devlet_anonymous;
        if is_wide(manifest) {
            let tree: wide::EligibilityTree = get(anonymous, EDEVLET, &path)
                .await
                .map_err(Failure::into_text)?;
            return sign::check_eligibility_wide(
                &tree,
                id,
                manifest.tree_depth,
                &self.trust.e_devlet,
            );
        }
        let tree: EligibilityTree = get(anonymous, EDEVLET, &path)
            .await
            .map_err(Failure::into_text)?;
        sign::check_eligibility(&tree, id, manifest.tree_depth, &self.trust.e_devlet)
    }

    async fn to_edevlet(&self, path: &str, body: &impl Serialize) -> Result<(), Failure> {
        post(&self.clients.e_devlet, EDEVLET, path, body)
            .await
            .map(|_| ())
    }

    async fn to_voting(&self, path: &str, body: &impl Serialize) -> Result<(), Failure> {
        post(&self.clients.voting, VOTING, path, body)
            .await
            .map(|_| ())
    }
}

/// Whether the election is of the BabyBear⁸ profile: its trees, root and result are the wide ones.
fn is_wide(manifest: &Manifest) -> bool {
    matches!(manifest.proof_profile, ProofProfile::BabyBear8)
}

/// Downloads the result folder of `id`. Names and sizes are the server's claims: names outside the folder
/// are refused, and so is a folder that is larger than any election's.
async fn download(
    session: &Session,
    id: &ElectionId,
    to: &Scratch,
    on_progress: &OnProgress,
) -> Result<(), String> {
    let base = format!("/v1/admin/elections/{}/result-files", id.to_hex());
    let list: ResultFiles = session.get(&base).await.map_err(Failure::into_text)?;
    let files = list.files.len();
    if files > MAX_RESULT_FILES {
        return Err("the result folder has too many files".into());
    }
    let mut total = 0u64;
    for (done, file) in list.files.iter().enumerate() {
        on_progress(Progress::Downloading { done, files });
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

/// The command that gives the same signature in the terminal.
pub fn command(kind: Kind, id: &ElectionId, at: Option<u64>) -> String {
    let at = at.map(|t| format!(" --at {t}")).unwrap_or_default();
    format!("admin-cli sign {} {}{at}", kind.as_str(), id.to_hex())
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn kinds_and_their_commands() {
        for k in [
            Kind::Election,
            Kind::PreparationEnd,
            Kind::VotingRoot,
            Kind::Result,
        ] {
            assert_eq!(Kind::parse(k.as_str()), Some(k));
            // The panel reads the same word in JSON.
            assert_eq!(
                serde_json::to_string(&k).unwrap(),
                format!("\"{}\"", k.as_str())
            );
        }
        assert_eq!(Kind::parse("ohttp-keys"), None);
        let id = ElectionId::from_bytes(&[5; 28]).unwrap();
        assert_eq!(
            command(Kind::PreparationEnd, &id, Some(7)),
            format!("admin-cli sign preparation-end {} --at 7", "05".repeat(28))
        );
    }
}
