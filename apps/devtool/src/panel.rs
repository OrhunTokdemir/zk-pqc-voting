// SPDX-License-Identifier: MIT OR Apache-2.0

//! `scenario full --panel`: a person is the administration. They publish the election and sign the voting
//! root and the result in the panel (`admin-cli panel`, apps/admin-web); devtool brings the fake voters and
//! waits for each of these steps. It accepts only what the administration's key signed, like any device.
//!
//! The waits end only when the services stop: a person reads, types and may begin again.

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use zk_pqc_voting_admin_cli::sign::{AnyResult, check_result};
use zk_pqc_voting_admin_cli::text::time;
use zkv_api::admin::SignedResult;
use zkv_api::voting::{ElectionList, ResultResponse, verify_result};
use zkv_api::wide;
use zkv_core::ElectionId;
use zkv_core::manifest::{Manifest, ProofProfile, SignedManifest};
use zkv_pq_crypto::mldsa::PublicKey;

use crate::admin::{self, Keys};
use crate::net::Net;

/// The fake voters' age at a Unix time: all of them were born on 1 January 1990.
fn age_at(unix: u64) -> u64 {
    const BORN: u64 = 631_152_000;
    const YEAR: u64 = 31_556_952;
    unix.saturating_sub(BORN) / YEAR
}

/// What the fake voters need of an election to take part in it.
#[derive(Clone, Copy, Debug)]
pub struct Need {
    pub voters: usize,
    /// Voters the trees must hold: these, and a guest if there is one.
    pub room: usize,
    /// Where all of them live.
    pub province: u8,
    /// Seconds their preparation and their ballots take on this machine, with room to spare.
    pub preparation: u64,
    pub voting: u64,
    /// The proof profile the run's devices prove in (`--profile`): BabyBear⁸ or not.
    pub wide: bool,
}

impl Need {
    /// Why these voters cannot take part in `m`; `None` when they can. `now` in Unix seconds.
    fn misfit(&self, m: &Manifest, now: u64) -> Option<String> {
        let (s, c) = (&m.schedule, &m.voter_criteria);
        if s.registration_cutoff <= now {
            return Some("kayıt kesimi geçmiş".into());
        }
        if (m.proof_profile == ProofProfile::BabyBear8) != self.wide {
            return Some(format!(
                "ispat profili {} (bu koşu --profile {} ile başladı)",
                m.proof_profile.name(),
                if self.wide { "babybear8" } else { "babybear4" }
            ));
        }
        if !c.provinces.is_empty() && !c.provinces.contains(&self.province) {
            return Some(format!(
                "sahte seçmenlerin ili ({}) seçilmemiş",
                self.province
            ));
        }
        let age = age_at(s.registration_cutoff);
        if age < u64::from(c.min_age) || c.max_age.is_some_and(|m| u64::from(m) < age) {
            return Some("yaş sınırları sahte seçmenleri dışarıda bırakıyor".into());
        }
        if self.room > 1 << m.tree_depth {
            return Some(format!("en çok seçmen sayısı {} altında", self.room));
        }
        for (what, from, to, need) in [
            (
                "hazırlık",
                s.preparation_start,
                s.preparation_end,
                self.preparation,
            ),
            ("oylama", s.voting_start, s.voting_end, self.voting),
        ] {
            if to - from < need {
                return Some(format!("{what} süresi en az {need} saniye olmalı"));
            }
        }
        None
    }

    /// A schedule for a trial by hand, in whole minutes from now: time to fill in the wizard and read what
    /// is signed, a preparation long enough to be ended early, and time to sign the voting root.
    fn proposal(&self, now: u64) -> [(&'static str, u64); 5] {
        let minutes = |secs: u64| secs.div_ceil(60) * 60;
        let cutoff = minutes(now) + 6 * 60;
        let end = cutoff + minutes(self.preparation).max(8 * 60);
        let open = end + 2 * 60;
        [
            ("Kayıt için son an", cutoff),
            ("Hazırlık başlangıcı", cutoff),
            ("Hazırlık bitişi", end),
            ("Oylama başlangıcı", open),
            ("Oylama bitişi", open + minutes(self.voting).max(3 * 60)),
        ]
    }
}

/// The elections on the voting server.
async fn listed(net: &Net) -> Result<ElectionList, String> {
    let a = Net::get(&net.voting, "/v1/elections").await?;
    if !a.ok() {
        return Err(format!("elections: {}", a.code()));
    }
    a.json()
}

/// Waits until the person at the panel publishes an election the fake voters can take part in, and returns
/// its manifest, checked with the administration's key. Others are named with the reason and left alone.
pub async fn wait_for_election(
    net: &Net,
    admin: &PublicKey,
    need: &Need,
) -> Result<SignedManifest, String> {
    let ids = |l: &ElectionList| -> HashSet<ElectionId> {
        l.elections
            .iter()
            .map(|e| e.manifest.manifest.election_id)
            .collect()
    };
    let mut seen = ids(&listed(net).await?);
    eprintln!(
        "devtool: {} sahte seçmen kayıtlı (Ankara, 1990 doğumlu). Panelde bir oylama hazırlayıp imzalayın.",
        need.voters
    );
    eprintln!("devtool: denemeye uygun bir takvim (Türkiye saati):");
    for (what, at) in need.proposal(crate::net::now()) {
        eprintln!("devtool:   {what:<20} {}", time(at));
    }
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let list = listed(net).await?;
        for e in &list.elections {
            if !seen.insert(e.manifest.manifest.election_id) {
                continue;
            }
            let manifest = e
                .manifest
                .verify(admin)
                .map_err(|e| format!("the published manifest: {e}"))?;
            match need.misfit(manifest, crate::net::now()) {
                None => {
                    // `make demo` reads this line: the refusal it showed for an earlier election is over.
                    eprintln!(
                        "devtool: sahte seçmenler bu oylamaya katılıyor: {}",
                        manifest.name
                    );
                    return Ok(e.manifest.clone());
                }
                Some(why) => eprintln!(
                    "devtool: sahte seçmenler bu oylamaya katılamaz: {why}. Yeni bir oylama hazırlayın."
                ),
            }
        }
    }
}

/// Waits for the result the person signed in the panel, checks the signature, and verifies the result
/// folder and the signed result against each other with the administration's own checks (admin-cli's
/// `check_result`), in the manifest's profile. Returns the signed result and the verifier's lines.
pub async fn wait_for_result(
    net: &Net,
    keys: &Keys,
    manifest: &Manifest,
    folder: &Path,
    eligible: u32,
    limit: Duration,
) -> Result<(SignedResult, Vec<String>), String> {
    let path = format!("/v1/elections/{}/result", manifest.election_id.to_hex());
    let answer = admin::poll(net, &path, limit).await?;
    let admin_key = keys.admin.public_key();
    let signed = if manifest.proof_profile == ProofProfile::BabyBear8 {
        let answer: wide::ResultResponse = answer.json()?;
        wide::verify_result(&answer, admin_key, manifest)
            .map_err(|e| format!("the signed result: {e}"))?;
        SignedResult::Wide(answer.result)
    } else {
        let answer: ResultResponse = answer.json()?;
        verify_result(&answer, admin_key, manifest)
            .map_err(|e| format!("the signed result: {e}"))?;
        SignedResult::Narrow(answer.result)
    };
    let result = match &signed {
        SignedResult::Narrow(s) => AnyResult::Narrow(s.statement.clone()),
        SignedResult::Wide(s) => AnyResult::Wide(s.statement.clone()),
    };
    let (dir, manifest) = (folder.to_path_buf(), manifest.clone());
    let lines = tokio::task::spawn_blocking(move || {
        check_result(&dir, &manifest, &result, eligible, &mut |_| {})
    })
    .await
    .map_err(|_| "verifier task failed")??;
    Ok((signed, lines))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin::ManifestSpec;
    use zkv_core::manifest::{EthAddress, Schedule, SolanaAddress};
    use zkv_core::profile::ArweaveProfile;
    use zkv_pq_crypto::mldsa::{Seed, SigningKey};

    const NOW: u64 = 1_800_000_030;
    const NEED: Need = Need {
        voters: 8,
        room: 8,
        province: 6,
        preparation: 40,
        voting: 50,
        wide: false,
    };

    /// The election of the proposed schedule, as the wizard would make it.
    fn proposed() -> Manifest {
        let key = |n: u8| SigningKey::from_seed(&Seed::from_bytes([n; 32])).unwrap();
        let keys = Keys {
            admin: key(1),
            edevlet: key(2).public_key().clone(),
            server: key(3).public_key().clone(),
        };
        let [cutoff, start, end, open, close] = NEED.proposal(NOW).map(|(_, at)| at);
        let spec = ManifestSpec {
            id: ElectionId::from_bytes(&[7; 28]).unwrap(),
            candidates: 2,
            tree_depth: 3,
            proof_profile: zkv_core::manifest::ProofProfile::BabyBear4 { group_size: 4 },
            schedule: Schedule {
                registration_cutoff: cutoff,
                preparation_start: start,
                preparation_end: end,
                voting_start: open,
                voting_end: close,
            },
            ethereum: zkv_core::profile::EthProfile::Anvil,
            contracts: Vec::new(),
            institution: EthAddress([1; 20]),
            arweave: ArweaveProfile::Arlocal,
            publisher: SolanaAddress([1; 32]),
            province: 6,
        };
        admin::manifest(&spec, &keys).unwrap().manifest
    }

    #[test]
    fn the_proposed_schedule_is_in_whole_minutes_and_fits_the_voters() {
        let m = proposed();
        assert!(NEED.proposal(NOW).iter().all(|(_, at)| at % 60 == 0));
        assert!(m.schedule.registration_cutoff >= NOW + 5 * 60);
        assert_eq!(NEED.misfit(&m, NOW), None);
    }

    #[test]
    fn an_election_without_room_for_the_voters_is_named_with_the_reason() {
        let with = |change: fn(&mut Manifest)| {
            let mut m = proposed();
            change(&mut m);
            NEED.misfit(&m, NOW)
        };
        for (change, why) in [
            (
                (|m| m.schedule.registration_cutoff = NOW) as fn(&mut Manifest),
                "kesimi",
            ),
            (|m| m.voter_criteria.provinces = vec![34], "ili"),
            (|m| m.voter_criteria.min_age = 65, "yaş"),
            (|m| m.voter_criteria.max_age = Some(30), "yaş"),
            (|m| m.tree_depth = 2, "sayısı"),
            (
                |m| m.proof_profile = ProofProfile::BabyBear8,
                "ispat profili",
            ),
            (
                |m| m.schedule.preparation_end = m.schedule.preparation_start + 39,
                "hazırlık",
            ),
            (
                |m| m.schedule.voting_end = m.schedule.voting_start + 49,
                "oylama",
            ),
        ] {
            assert!(with(change).is_some_and(|w| w.contains(why)), "{why}");
        }
        // No province named: every province may vote.
        assert_eq!(with(|m| m.voter_criteria.provinces.clear()), None);
    }
}
