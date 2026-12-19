// SPDX-License-Identifier: MIT OR Apache-2.0

//! [`Voter`]: the object JavaScript holds. A thin layer over [`crate::device`]: bytes and text in, bytes,
//! text and fixed error codes out. Nothing here returns s; the caller cannot ask for it.
//!
//! Every step that changes what the device keeps is followed by [`Voter::save`]: the caller stores the
//! encrypted record *before* it sends the request the step belongs to, so a closed page never loses a vote
//! that may already be on its way.
//!
//! WebCrypto answers later (promises), and JavaScript may call the voter again in between. So no method of
//! [`Voter`] stays borrowed while it waits: opening a record and making a PIN's key are functions of their
//! own ([`open_record`], [`pin_key`]), and [`Voter::save`] takes a copy of the state first.

use std::time::Duration;

use js_sys::{Promise, Uint8Array};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;
use zeroize::{Zeroize, Zeroizing};
use zkv_api::voting::SurveyAnswer;
use zkv_core::{ElectionId, Vote};

use crate::device::{Anchors, Device, Outgoing, VerifiedImage};
use crate::error::Error;
use crate::exchange::{Answer, Exchange};
use crate::vault::{Header, Record, random};
use crate::webcrypto::AesKey;
use crate::{phrase, pin};

// wasm-bindgen turns any `std::error::Error` into a JavaScript `Error` whose message is its `Display`: for
// [`Error`] that is the fixed code.
type Js<T> = core::result::Result<T, JsError>;

fn id(hex: &str) -> Js<ElectionId> {
    ElectionId::from_hex(hex).map_err(|_| Error::UnknownElection.into())
}

fn json(value: &impl serde::Serialize) -> Js<String> {
    serde_json::to_string(value).map_err(|_| Error::MalformedAnswer.into())
}

/// The device's clock, Unix seconds.
fn now() -> u64 {
    (js_sys::Date::now() / 1000.0) as u64
}

/// An anonymous request, encrypted for the relay, and later its answer.
#[wasm_bindgen]
pub struct RelayRequest {
    exchange: Exchange,
    answer: Option<Answer>,
}

#[wasm_bindgen]
impl RelayRequest {
    /// The body of `POST /v1/ohttp` (media type `message/ohttp-req`).
    #[wasm_bindgen(getter)]
    pub fn body(&self) -> Vec<u8> {
        self.exchange.body().to_vec()
    }

    /// Decrypts the relay's 200 answer and returns the service's HTTP status. The body stays inside: the
    /// matching `*Answer` step of the voter reads it.
    pub fn open(&mut self, encrypted: &[u8]) -> Js<u16> {
        let answer = self.exchange.open(encrypted)?;
        let status = answer.status;
        self.answer = Some(answer);
        Ok(status)
    }
}

impl RelayRequest {
    fn answered(&self) -> Js<&Answer> {
        self.answer.as_ref().ok_or_else(|| Error::WrongStep.into())
    }
}

/// The key that encrypts the device's record, made from the PIN.
#[wasm_bindgen]
#[derive(Clone)]
pub struct PinKey {
    header: Header,
    key: AesKey,
}

/// The key of a newly chosen PIN, under a fresh salt. Refuses a PIN that breaks the rules
/// ([`crate::pin`]). One Argon2id run.
#[wasm_bindgen(js_name = pinKey)]
pub async fn pin_key(pin: String) -> Js<PinKey> {
    let pin = Zeroizing::new(pin);
    pin::check(&pin)?;
    let header = Header::new()?;
    let key = AesKey::import(&*header.key(&pin)?).await?;
    Ok(PinKey { header, key })
}

/// A decrypted record on its way into a [`Voter`]. JavaScript can only pass it on.
#[wasm_bindgen]
pub struct OpenedRecord {
    key: PinKey,
    plaintext: Zeroizing<Vec<u8>>,
}

/// Decrypts a stored record. `wrong_pin` if the PIN is wrong or the record was altered (the two look the
/// same). One Argon2id run.
#[wasm_bindgen(js_name = openRecord)]
pub async fn open_record(record: Vec<u8>, pin: String) -> Js<OpenedRecord> {
    let pin = Zeroizing::new(pin);
    let record = Record::from_bytes(&record)?;
    let key = AesKey::import(&*record.header.key(&pin)?).await?;
    let plaintext = key
        .open(&record.nonce, &record.header.aad()?, &record.ciphertext)
        .await?
        .ok_or(Error::WrongPin)?;
    Ok(OpenedRecord {
        key: PinKey {
            header: record.header,
            key,
        },
        plaintext,
    })
}

/// A candidate's picture that matches the signed manifest.
#[wasm_bindgen]
pub struct VoterImage(VerifiedImage);

#[wasm_bindgen]
impl VoterImage {
    /// The candidate's place on the ballot (the `vote` of a ballot for them).
    #[wasm_bindgen(getter)]
    pub fn vote(&self) -> u32 {
        self.0.vote.0
    }

    /// `image/jpeg` or `image/png`.
    #[wasm_bindgen(getter, js_name = mediaType)]
    pub fn media_type(&self) -> String {
        self.0.media_type.to_owned()
    }

    #[wasm_bindgen(getter)]
    pub fn data(&self) -> Vec<u8> {
        self.0.data.clone()
    }
}

#[wasm_bindgen]
pub struct Voter {
    device: Device,
    /// The key of the current PIN, while the device is unlocked.
    key: Option<PinKey>,
}

#[wasm_bindgen]
impl Voter {
    /// A locked device with the application's two built-in public keys (base64).
    #[wasm_bindgen(constructor)]
    pub fn new(admin_key: &str, edevlet_key: &str) -> Js<Voter> {
        Ok(Self {
            device: Device::new(Anchors::from_base64(admin_key, edevlet_key)?),
            key: None,
        })
    }

    // --- Secret, PIN, record ---------------------------------------------------------------------------

    /// Draws a new s. It exists only in memory until [`Voter::protect`] and [`Voter::save`].
    pub fn generate(&mut self, replace: bool) -> Js<()> {
        self.device.generate(replace)?;
        self.key = None;
        Ok(())
    }

    /// Takes s from a recovery phrase.
    pub fn restore(&mut self, mut words: String, replace: bool) -> Js<()> {
        let done = self.device.restore(&words, replace);
        words.zeroize();
        done?;
        self.key = None;
        Ok(())
    }

    /// The 24 words, for the screen that shows them.
    pub fn phrase(&self) -> Js<String> {
        Ok(self.device.phrase()?.to_string())
    }

    /// Whether `word` is the phrase's word number `position` (0-based): the check that the voter wrote
    /// the phrase down.
    #[wasm_bindgen(js_name = phraseWordIs)]
    pub fn phrase_word_is(&self, position: usize, word: &str) -> Js<bool> {
        let words = self.device.phrase()?;
        Ok(words
            .split(' ')
            .nth(position)
            .is_some_and(|w| w == word.trim().to_lowercase()))
    }

    /// `count` different random positions in the phrase, ascending.
    #[wasm_bindgen(js_name = phrasePositions)]
    pub fn phrase_positions(count: usize) -> Js<Vec<u32>> {
        let mut positions = Vec::new();
        while positions.len() < count.min(phrase::WORDS) {
            // 256 is not a multiple of 24: draws of 240 and above are drawn again, so every position is
            // equally likely.
            let [b] = random::<1>()?;
            let p = u32::from(b) % phrase::WORDS as u32;
            if b < 240 && !positions.contains(&p) {
                positions.push(p);
            }
        }
        positions.sort_unstable();
        Ok(positions)
    }

    /// Takes the state of an opened record, and its key for the next [`Voter::save`].
    pub fn adopt(&mut self, opened: OpenedRecord) -> Js<()> {
        self.device.import(&opened.plaintext)?;
        self.key = Some(opened.key);
        Ok(())
    }

    /// From now on records are encrypted under `key`: a first PIN, or a new one.
    pub fn protect(&mut self, key: PinKey) -> Js<()> {
        if !self.device.has_secret() {
            return Err(Error::Locked.into());
        }
        self.key = Some(key);
        Ok(())
    }

    /// The encrypted record of the state at this moment, to store (a promise of a `Uint8Array`). A fresh
    /// nonce each time.
    pub fn save(&self) -> Js<Promise> {
        let PinKey { header, key } = self.key.clone().ok_or(Error::Locked)?;
        let nonce = random()?;
        let aad = header.aad()?;
        let plaintext = self.device.export()?;
        Ok(future_to_promise(async move {
            let sealed = async {
                let ciphertext = key.seal(&nonce, &aad, &plaintext).await?;
                Record {
                    header,
                    nonce,
                    ciphertext,
                }
                .to_bytes()
            };
            match sealed.await {
                Ok(bytes) => Ok(Uint8Array::from(&bytes[..]).into()),
                Err(e) => Err(JsError::from(e).into()),
            }
        }))
    }

    #[wasm_bindgen(getter, js_name = isUnlocked)]
    pub fn is_unlocked(&self) -> bool {
        self.key.is_some() && self.device.has_secret()
    }

    // --- Registration --------------------------------------------------------------------------------------

    #[wasm_bindgen(getter, js_name = isRegistered)]
    pub fn is_registered(&self) -> bool {
        self.device.is_registered()
    }

    /// K's fingerprint, computed on this device.
    pub fn fingerprint(&self) -> Js<String> {
        Ok(self.device.fingerprint()?)
    }

    #[wasm_bindgen(js_name = registrationRequest)]
    pub fn registration_request(&self, identity: &str, mut password: String) -> Js<Vec<u8>> {
        let body = self.device.registration_request(identity, &password);
        password.zeroize();
        Ok(body?.to_vec())
    }

    #[wasm_bindgen(js_name = registrationAnswer)]
    pub fn registration_answer(&mut self, status: u16, body: &[u8]) -> Js<()> {
        Ok(self.device.registration_answer(status, body)?)
    }

    #[wasm_bindgen(js_name = registrationStatusRequest)]
    pub fn registration_status_request(identity: &str, mut password: String) -> Js<Vec<u8>> {
        let body = Device::registration_status_request(identity, &password);
        password.zeroize();
        Ok(body?.to_vec())
    }

    /// `"none"`, `"mine"` or `"another"` (JSON text).
    #[wasm_bindgen(js_name = registrationStatusAnswer)]
    pub fn registration_status_answer(&self, status: u16, body: &[u8]) -> Js<String> {
        json(&self.device.registration_status_answer(status, body)?)
    }

    // --- Gateway keys, elections -------------------------------------------------------------------------------

    #[wasm_bindgen(js_name = acceptOhttpKeys)]
    pub fn accept_ohttp_keys(&mut self, status: u16, body: &[u8]) -> Js<()> {
        Ok(self.device.accept_ohttp_keys(status, body, now())?)
    }

    /// Whether there are checked gateway keys that have not expired.
    #[wasm_bindgen(getter, js_name = hasOhttpKeys)]
    pub fn has_ohttp_keys(&self) -> bool {
        self.device.gateway(now()).is_ok()
    }

    /// Returns how many listed elections were refused.
    #[wasm_bindgen(js_name = acceptElections)]
    pub fn accept_elections(&mut self, status: u16, body: &[u8]) -> Js<usize> {
        Ok(self.device.accept_elections(status, body)?)
    }

    /// The elections that passed the checks (JSON, [`crate::device::ElectionView`]).
    pub fn elections(&self) -> Js<String> {
        json(&self.device.elections())
    }

    pub fn election(&self, election: &str) -> Js<String> {
        json(&self.device.election(&id(election)?)?)
    }

    /// The candidates' pictures that match the signed manifest; the others are missing from the list.
    #[wasm_bindgen(js_name = acceptImages)]
    pub fn accept_images(&self, election: &str, status: u16, body: &[u8]) -> Js<Vec<VoterImage>> {
        let images = self.device.accept_images(&id(election)?, status, body)?;
        Ok(images.into_iter().map(VoterImage).collect())
    }

    // --- Preparation ---------------------------------------------------------------------------------------------

    #[wasm_bindgen(js_name = acceptEligibilityTree)]
    pub fn accept_eligibility_tree(&mut self, election: &str, status: u16, body: &[u8]) -> Js<()> {
        Ok(self
            .device
            .accept_eligibility_tree(&id(election)?, status, body)?)
    }

    #[wasm_bindgen(js_name = provePermit)]
    pub fn prove_permit(&mut self, election: &str) -> Js<()> {
        Ok(self.device.prove_permit(&id(election)?)?)
    }

    #[wasm_bindgen(js_name = permitRequest)]
    pub fn permit_request(&self, election: &str) -> Js<RelayRequest> {
        self.relay(self.device.permit_request(&id(election)?)?)
    }

    #[wasm_bindgen(js_name = permitAnswer)]
    pub fn permit_answer(&mut self, election: &str, request: &RelayRequest) -> Js<()> {
        let a = request.answered()?;
        Ok(self
            .device
            .permit_answer(&id(election)?, a.status, &a.body)?)
    }

    #[wasm_bindgen(js_name = commitmentRequest)]
    pub fn commitment_request(&self, election: &str) -> Js<RelayRequest> {
        self.relay(self.device.commitment_request(&id(election)?)?)
    }

    #[wasm_bindgen(js_name = commitmentStatusRequest)]
    pub fn commitment_status_request(&self, election: &str) -> Js<RelayRequest> {
        self.relay(self.device.commitment_status_request(&id(election)?)?)
    }

    /// Returns whether the commitment is decided.
    #[wasm_bindgen(js_name = commitmentAnswer)]
    pub fn commitment_answer(&mut self, election: &str, request: &RelayRequest) -> Js<bool> {
        let a = request.answered()?;
        Ok(self
            .device
            .commitment_answer(&id(election)?, a.status, &a.body)?)
    }

    // --- Voting ----------------------------------------------------------------------------------------------------

    #[wasm_bindgen(js_name = acceptVotingTree)]
    pub fn accept_voting_tree(&mut self, election: &str, status: u16, body: &[u8]) -> Js<()> {
        Ok(self
            .device
            .accept_voting_tree(&id(election)?, status, body)?)
    }

    #[wasm_bindgen(js_name = proveBallot)]
    pub fn prove_ballot(&mut self, election: &str, vote: u32) -> Js<()> {
        Ok(self.device.prove_ballot(&id(election)?, Vote(vote))?)
    }

    #[wasm_bindgen(js_name = ballotRequest)]
    pub fn ballot_request(&self, election: &str) -> Js<RelayRequest> {
        self.relay(self.device.ballot_request(&id(election)?)?)
    }

    #[wasm_bindgen(js_name = ballotStatusRequest)]
    pub fn ballot_status_request(&self, election: &str) -> Js<RelayRequest> {
        self.relay(self.device.ballot_status_request(&id(election)?)?)
    }

    /// Returns whether the ballot is decided.
    #[wasm_bindgen(js_name = ballotAnswer)]
    pub fn ballot_answer(&mut self, election: &str, request: &RelayRequest) -> Js<bool> {
        let a = request.answered()?;
        Ok(self
            .device
            .ballot_answer(&id(election)?, a.status, &a.body)?)
    }

    #[wasm_bindgen(js_name = receiptFile)]
    pub fn receipt_file(&self, election: &str) -> Js<String> {
        Ok(self.device.receipt_file(&id(election)?)?)
    }

    // --- Survey ------------------------------------------------------------------------------------------------------

    /// Proves the survey answer `confirm` or `dispute` (about half a second).
    #[wasm_bindgen(js_name = proveSurvey)]
    pub fn prove_survey(&mut self, election: &str, answer: &str) -> Js<()> {
        let answer = SurveyAnswer::from_name(answer).ok_or(Error::WrongStep)?;
        Ok(self.device.prove_survey(&id(election)?, answer)?)
    }

    #[wasm_bindgen(js_name = surveyRequest)]
    pub fn survey_request(&self, election: &str) -> Js<RelayRequest> {
        self.relay(self.device.survey_request(&id(election)?)?)
    }

    /// The answer that stands (JSON, `zkv_api::voting::SurveyResponse`).
    #[wasm_bindgen(js_name = surveyAnswer)]
    pub fn survey_answer(&self, request: &RelayRequest) -> Js<String> {
        let a = request.answered()?;
        json(&self.device.survey_answer(a.status, &a.body)?)
    }

    // --- Result ------------------------------------------------------------------------------------------------------

    /// The signed result (JSON: the fields of `zkv_core::statement::ElectionResult`, or of its BabyBear⁸
    /// twin, whose receipt commitment is 120 hex characters), after the checks.
    #[wasm_bindgen(js_name = acceptResult)]
    pub fn accept_result(&self, election: &str, status: u16, body: &[u8]) -> Js<String> {
        json(&self.device.accept_result(&id(election)?, status, body)?)
    }

    /// The publication record (JSON, `zkv_api::voting::Publication`): the server's word.
    #[wasm_bindgen(js_name = acceptPublication)]
    pub fn accept_publication(status: u16, body: &[u8]) -> Js<String> {
        json(&Device::accept_publication(status, body)?)
    }

    /// Encrypts `request` to the checked gateway key.
    fn relay(&self, request: Outgoing) -> Js<RelayRequest> {
        Ok(RelayRequest {
            exchange: Exchange::seal(self.device.gateway(now())?, &request)?,
            answer: None,
        })
    }
}

/// A random wait in milliseconds, uniform in `[0, max]` (`zkv_ohttp::delay`).
#[wasm_bindgen(js_name = randomDelay)]
pub fn random_delay(max_ms: u32) -> Js<u32> {
    let d = zkv_ohttp::delay::random_delay(Duration::from_millis(u64::from(max_ms)))
        .map_err(|_| Error::Crypto)?;
    Ok(u32::try_from(d.as_millis()).unwrap_or(max_ms))
}
