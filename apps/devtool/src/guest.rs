// SPDX-License-Identifier: MIT OR Apache-2.0

//! The guest (`scenario full --guest S`): one more voter of the run, who uses the voter application in a
//! browser. `make e2e-web` drives the browser with a test, `make e2e-web ARGS=--manual` leaves it to a
//! person. devtool never has the guest's secret: it opens the account, waits for the registration and
//! afterwards finds the ballot in the published list.
//!
//! Files in the run folder (0600):
//! - `guest.json` (written here): the identity and password of the guest's TEST- account;
//! - `guest-receipt.json` (written by the browser test): the receipt the application let the voter
//!   download. A person at the browser need not put one there; then only the list is checked.

use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use zk_pqc_voting_edevlet_mock::accounts::TestAccount;
use zkv_api::API_VERSION;
use zkv_api::edevlet::{Password, StatusRequest, StatusResponse};
use zkv_core::profile::ArweaveProfile;
use zkv_core::statement::Signed;
use zkv_core::{ElectionId, Vote};
use zkv_pq_crypto::mldsa::PublicKey;

use crate::net::Net;
use crate::profile::Run;
use crate::store;

const INVITATION: &str = "guest.json";
const RECEIPT: &str = "guest-receipt.json";

/// Longest wait for the registration: a person writes down 24 words first.
const REGISTRATION_WAIT: Duration = Duration::from_secs(20 * 60);

/// What the browser's side needs: `guest.json`. Never printed or logged.
#[derive(Clone, Serialize, Deserialize)]
pub struct Guest {
    /// The election the run will publish (hex).
    election: String,
    identity: String,
    password: String,
}

/// Removes the files of an earlier run in the same folder.
pub fn clear(dir: &Path) -> Result<(), String> {
    for name in [INVITATION, RECEIPT] {
        let path = dir.join(name);
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{}: {e}", path.display()));
            }
            _ => {}
        }
    }
    Ok(())
}

impl Guest {
    pub fn new(election: &str, identity: String, password: String) -> Self {
        Self {
            election: election.to_owned(),
            identity,
            password,
        }
    }

    pub fn account(&self, birth_date: &str, province: u8) -> TestAccount {
        TestAccount {
            identity: self.identity.clone(),
            password: self.password.clone(),
            birth_date: birth_date.into(),
            province,
        }
    }

    /// Writes `guest.json`: the account exists and the browser may begin.
    pub fn invite(&self, dir: &Path) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        store::private_file(&dir.join(INVITATION), &json)?;
        eprintln!(
            "devtool: waiting for the guest's registration; the account is in {}",
            dir.join(INVITATION).display()
        );
        Ok(())
    }

    /// Asks e-Devlet, with the guest's own account, until a key is registered.
    pub async fn wait_for_registration(&self, net: &Net) -> Result<(), String> {
        let started = Instant::now();
        while started.elapsed() < REGISTRATION_WAIT {
            let request = StatusRequest {
                v: API_VERSION,
                identity: self.identity.clone(),
                password: Password::new(self.password.clone()),
            };
            let answer = net
                .direct_post(&net.edevlet_identified, "/v1/registration/status", &request)
                .await?;
            // A busy service is asked again like one without a key; a refused login never passes.
            if answer.ok() {
                let status: StatusResponse = answer.json()?;
                if status.registration_key.is_some() {
                    return Ok(());
                }
            } else if answer.code() == "unauthorized" {
                return Err("e-Devlet refused the guest's account".into());
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        Err("the guest did not register in time".into())
    }

    /// Values that no public file may contain.
    pub fn private_values(&self) -> [String; 2] {
        [self.identity.clone(), self.password.clone()]
    }
}

/// Whether a guest may take part in an election whose items go to `arweave`: only where nothing is permanent.
pub fn allowed(arweave: ArweaveProfile) -> Result<(), String> {
    match arweave {
        ArweaveProfile::Arlocal | ArweaveProfile::TurboDev => Ok(()),
        ArweaveProfile::ArweaveMainnet => Err("--guest: not with arweave-mainnet".into()),
    }
}

/// The published (N_e, vote) that no fake voter cast: the guest's ballot, if there is one. More than one
/// means that somebody else's ballot was counted. `N` is the profile's N_e.
pub fn find_ballot<N: Copy + Eq>(
    published: &[(N, Vote)],
    counted: &[(N, Vote, [u8; 32])],
) -> Result<Option<(N, Vote)>, String> {
    let mut others = published
        .iter()
        .filter(|(nullifier, _)| counted.iter().all(|(n, _, _)| n != nullifier));
    let found = others.next().copied();
    match others.count() {
        0 => Ok(found),
        more => Err(format!("{} published ballots are nobody's", more + 1)),
    }
}

/// Compares the guest's published ballot with the receipt the browser saved (the profile's signed receipt).
/// Returns the check's result and what the report says about it (no N_e and no vote).
pub fn compare<P: Run>(
    found: Option<&(P::Nullifier, Vote)>,
    dir: &Path,
    server: &PublicKey,
    id: &ElectionId,
) -> Result<(bool, &'static str), String> {
    let file = match std::fs::read(dir.join(RECEIPT)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((
                true,
                match found {
                    Some(_) => "1 oy; fiş dosyası verilmedi",
                    None => "misafir oy vermedi",
                },
            ));
        }
        Err(e) => return Err(format!("{RECEIPT}: {e}")),
    };
    let receipt: Signed<P::Receipt> =
        serde_json::from_slice(&file).map_err(|_| "the guest's receipt is not readable")?;
    let Ok(receipt) = receipt.verify(server) else {
        return Ok((false, "fişin imzası geçersiz"));
    };
    let Some(&(nullifier, vote)) = found else {
        return Ok((false, "fiş var, oy listede yok"));
    };
    let same = P::receipt_fits(receipt, id)
        && P::receipt_nullifier(receipt) == nullifier
        && P::receipt_vote(receipt) == vote;
    Ok((
        same,
        if same {
            "1 oy; fişle aynı"
        } else {
            "oy fişten farklı"
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn election() -> ElectionId {
        ElectionId::from_bytes(&[7; 28]).unwrap()
    }

    fn entry(n: u8, vote: u32) -> (zkv_core::Nullifier, Vote) {
        (
            zkv_core::Secret::from_bytes([n; 32]).nullifier(&election()),
            Vote(vote),
        )
    }

    /// `make demo` always has a guest, on turbo-dev as well.
    #[test]
    fn a_guest_takes_part_only_where_nothing_is_permanent() {
        assert_eq!(allowed(ArweaveProfile::Arlocal), Ok(()));
        assert_eq!(allowed(ArweaveProfile::TurboDev), Ok(()));
        assert!(allowed(ArweaveProfile::ArweaveMainnet).is_err());
    }

    #[test]
    fn the_guest_is_the_one_entry_that_is_no_fake_voters() {
        let mut all = vec![entry(1, 0), entry(2, 1), entry(3, 2)];
        all.sort_by_key(|e| e.0);
        let of = |keep: &[u32]| -> Vec<_> {
            all.iter()
                .filter(|e| keep.contains(&e.1.0))
                .map(|e| (e.0, e.1, [0; 32]))
                .collect()
        };
        assert_eq!(find_ballot(&all, &of(&[0, 1, 2])), Ok(None));
        let found = find_ballot(&all, &of(&[0, 1])).unwrap();
        assert_eq!(found, Some(entry(3, 2)));
        // Two unknown ballots: one of them is not the guest's.
        assert!(find_ballot(&all, &of(&[0])).is_err());
    }

    #[test]
    fn the_account_file_is_private_and_removed_with_the_receipt_before_a_new_run() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("zkv-devtool-guest-{}", std::process::id()));
        store::private_dir(&dir).unwrap();
        let guest = Guest::new("00", "TEST-x-guest".into(), "pw".into());
        guest.invite(&dir).unwrap();
        let file = dir.join(INVITATION);
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        std::fs::write(dir.join(RECEIPT), b"{}").unwrap();
        clear(&dir).unwrap();
        clear(&dir).unwrap(); // nothing left: not an error
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
