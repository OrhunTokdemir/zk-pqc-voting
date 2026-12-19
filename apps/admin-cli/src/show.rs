// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the administration reads before it signs: every field of the signed content, in words. Text that
//! came from outside is written through [`clean`].
//!
//! The content is a list of [`Line`]s. The terminal prints them ([`Line::terminal`]); the panel gets the same
//! list as JSON and draws it. So both show the same words, and there is one place that decides them.

use crate::sign::AnyResult;
use zk_pqc_voting_verifier_cli::NO_BALLOTS;
use zkv_api::images::{CandidateImage, ImageType};
use zkv_core::manifest::Manifest;

use serde::Serialize;

use crate::keyfile::fingerprint;
use crate::text::{Lang, clean, duration, time};

/// What kind of line it is: the panel draws each kind differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    /// Opens a group; the lines below it are one level deeper.
    Heading,
    /// A label with its value, or plain text.
    Text,
    /// What the administration must not overlook.
    Warning,
    /// A check this computer made, with its outcome.
    Check,
}

/// One line of what is shown before a signature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Line {
    pub kind: LineKind,
    /// How deep the line stands under the last heading; 0 is the outermost.
    pub level: u8,
    /// What `text` is the value of.
    pub label: Option<String>,
    pub text: String,
}

impl Line {
    fn new(kind: LineKind, level: u8, label: Option<&str>, text: impl Into<String>) -> Self {
        Self {
            kind,
            level,
            label: label.map(str::to_owned),
            text: text.into(),
        }
    }

    /// The title of a group.
    pub fn heading(text: impl Into<String>) -> Self {
        Self::new(LineKind::Heading, 0, None, text)
    }

    /// `label: value`.
    pub fn field(label: &str, value: impl Into<String>) -> Self {
        Self::new(LineKind::Text, 0, Some(label), value)
    }

    /// A sentence.
    pub fn text(text: impl Into<String>) -> Self {
        Self::new(LineKind::Text, 0, None, text)
    }

    /// A sentence that must not be overlooked.
    pub fn warning(text: impl Into<String>) -> Self {
        Self::new(LineKind::Warning, 0, None, text)
    }

    /// The outcome of a check.
    pub fn check(text: impl Into<String>) -> Self {
        Self::new(LineKind::Check, 0, None, text)
    }

    /// The same line, `level` steps under its heading.
    pub fn under(mut self, level: u8) -> Self {
        self.level = level;
        self
    }

    /// The line as the terminal prints it.
    pub fn terminal(&self) -> String {
        let indent = "  ".repeat(self.level.into());
        match &self.label {
            Some(label) => format!("{indent}{label}: {}", self.text),
            None if self.kind == LineKind::Heading => format!("{indent}{}:", self.text),
            None => format!("{indent}{}", self.text),
        }
    }
}

/// Thousands separated: `1.024` in Turkish, `1,024` in English.
pub fn count(lang: Lang, n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(lang.pick(".", ","));
        }
        out.push(c);
    }
    out
}

/// `part` of `whole` in percent, one decimal.
fn percent(lang: Lang, part: u32, whole: u32) -> String {
    if whole == 0 {
        return String::new();
    }
    let tenths = (u64::from(part) * 1000 + u64::from(whole) / 2) / u64::from(whole);
    let comma = lang.pick(",", ".");
    match lang {
        Lang::Tr => format!("%{}{comma}{}", tenths / 10, tenths % 10),
        Lang::En => format!("{}{comma}{} %", tenths / 10, tenths % 10),
    }
}

/// Every field of a manifest, with the pictures it names (empty if they are not at hand).
pub fn manifest(lang: Lang, m: &Manifest, images: &[CandidateImage]) -> Vec<Line> {
    let mut out = vec![
        Line::field(lang.pick("Oylama", "Election"), clean(&m.name)),
        Line::field(lang.pick("Kimlik", "Id"), m.election_id.to_hex()),
        Line::heading(lang.pick("Adaylar", "Candidates")),
    ];
    for c in &m.candidates {
        out.push(Line::text(format!("{}. {}", c.number, clean(&c.name))).under(1));
        if !c.description.is_empty() {
            out.push(Line::text(clean(&c.description)).under(2));
        }
        out.push(Line::text(picture(lang, c.number, c.image, images)).under(2));
    }
    out.push(Line::field(
        lang.pick("Boş oy", "Blank vote"),
        if m.blank_vote {
            lang.pick("var (son seçenek)", "yes (the last choice)")
        } else {
            lang.pick("yok", "no")
        },
    ));
    out.push(Line::field(
        lang.pick("Seçmenler", "Voters"),
        voters(lang, m),
    ));
    let s = &m.schedule;
    out.push(Line::heading(lang.pick(
        "Takvim (Türkiye saati, UTC+3)",
        "Schedule (Türkiye time, UTC+3)",
    )));
    out.push(
        Line::field(
            lang.pick("Kayıt kesimi", "Registration cutoff"),
            time(s.registration_cutoff),
        )
        .under(1),
    );
    for (what, from, to) in [
        (
            lang.pick("Hazırlık", "Preparation"),
            s.preparation_start,
            s.preparation_end,
        ),
        (lang.pick("Oylama", "Voting"), s.voting_start, s.voting_end),
    ] {
        out.push(
            Line::field(
                what,
                format!(
                    "{} – {} ({})",
                    time(from),
                    time(to),
                    duration(lang, to.saturating_sub(from))
                ),
            )
            .under(1),
        );
    }
    let most = count(lang, 1u64 << m.tree_depth.min(63));
    out.push(Line::field(
        lang.pick("Ağaç derinliği", "Tree depth"),
        match lang {
            Lang::Tr => format!("{} (en çok {most} seçmen)", m.tree_depth),
            Lang::En => format!("{} (at most {most} voters)", m.tree_depth),
        },
    ));
    out.push(Line::field(
        lang.pick("İspat profili", "Proof profile"),
        m.proof_profile.name().to_owned(),
    ));
    if let Some(group_size) = m.group_size() {
        out.push(Line::field(
            lang.pick("Grup ispatı başına oy", "Ballots per group proof"),
            group_size.to_string(),
        ));
    }
    out.push(Line::field(
        "Ethereum",
        format!(
            "{} (chain id {}), {} {}",
            m.ethereum.profile.as_str(),
            m.ethereum.chain_id,
            lang.pick("kurumun hesabı", "the institution's account"),
            m.ethereum.institution_address
        ),
    ));
    for c in &m.ethereum.contracts {
        out.push(Line::field(&clean(&c.name), c.address.to_string()).under(1));
    }
    out.push(Line::field(
        "Arweave",
        format!(
            "{}, {} {}",
            m.arweave.profile.as_str(),
            lang.pick("yayıncı", "publisher"),
            m.arweave.publisher
        ),
    ));
    out.push(Line::heading(lang.pick(
        "Anahtarlar (SHA-256; bu bilgisayarın ayarlarındakilerle aynı)",
        "Keys (SHA-256; the same as in this computer's settings)",
    )));
    for (who, key) in [
        ("e-Devlet", &m.keys.e_devlet),
        (lang.pick("Yönetim", "Administration"), &m.keys.admin),
        (
            lang.pick("Oylama sunucusu", "Voting server"),
            &m.keys.server,
        ),
    ] {
        out.push(Line::field(who, fingerprint(key)).under(1));
    }
    out
}

/// What is known about a candidate's picture: its type, size and digest.
fn picture(
    lang: Lang,
    number: u32,
    digest: Option<zkv_core::manifest::ImageDigest>,
    images: &[CandidateImage],
) -> String {
    let Some(digest) = digest else {
        return lang
            .pick(
                "resim yok (yer tutucu gösterilir)",
                "no picture (a placeholder is shown)",
            )
            .into();
    };
    let what = lang.pick("resim", "picture");
    let hash = hex::encode(digest.0);
    match images.iter().find(|i| i.number == number) {
        Some(i) => format!(
            "{what}: {}, {} {}, SHA-256 {hash}",
            match ImageType::of(&i.data.0) {
                Some(ImageType::Jpeg) => "JPEG",
                Some(ImageType::Png) => "PNG",
                None => "?",
            },
            count(lang, i.data.0.len() as u64),
            lang.pick("bayt", "bytes"),
        ),
        None => format!("{what}: SHA-256 {hash}"),
    }
}

/// Who may vote, by age and province.
fn voters(lang: Lang, m: &Manifest) -> String {
    let v = &m.voter_criteria;
    let age = match (lang, v.max_age) {
        (Lang::Tr, None) => format!("en az {} yaş", v.min_age),
        (Lang::Tr, Some(max)) => format!("{}–{max} yaş", v.min_age),
        (Lang::En, None) => format!("aged {} or older", v.min_age),
        (Lang::En, Some(max)) => format!("aged {} to {max}", v.min_age),
    };
    let where_ = if v.provinces.is_empty() {
        lang.pick("bütün iller", "every province").to_owned()
    } else {
        let codes: Vec<String> = v.provinces.iter().map(u8::to_string).collect();
        format!(
            "{} {}",
            lang.pick("il kodları", "province codes"),
            codes.join(", ")
        )
    };
    format!("{age}; {where_}")
}

/// The names of the choices in tally order: the candidates, then the blank vote.
fn choices(lang: Lang, m: &Manifest) -> Vec<String> {
    let mut names: Vec<String> = m
        .candidates
        .iter()
        .map(|c| format!("{}. {}", c.number, clean(&c.name)))
        .collect();
    if m.blank_vote {
        names.push(lang.pick("Boş oy", "Blank vote").into());
    }
    names
}

/// The result as it will be signed.
pub fn result(lang: Lang, m: &Manifest, r: &AnyResult) -> Vec<Line> {
    let mut out = vec![
        Line::field(lang.pick("Oylama", "Election"), clean(&m.name)),
        Line::field(lang.pick("Kimlik", "Id"), m.election_id.to_hex()),
        Line::field(
            lang.pick("İspat profili", "Proof profile"),
            m.proof_profile.name(),
        ),
        Line::field(
            lang.pick("Uygun seçmen", "Eligible voters"),
            count(lang, r.eligible().into()),
        ),
        Line::field(
            lang.pick("Hazırlanan seçmen", "Prepared voters"),
            count(lang, r.commitments().into()),
        ),
        Line::field(
            lang.pick("Geçerli oy", "Valid votes"),
            count(lang, r.valid_ballots().into()),
        ),
    ];
    for (name, votes) in choices(lang, m).into_iter().zip(r.tally()) {
        let votes = *votes;
        let share = percent(lang, votes, r.valid_ballots());
        let text = format!("{} {share}", count(lang, votes.into()));
        out.push(Line::field(&name, text.trim_end()).under(1));
    }
    if r.is_empty() {
        out.push(Line::warning(NO_BALLOTS));
        out.push(Line::warning(lang.pick(
            "Bu sonucun ispatı yoktur: yalnızca yayımlanan oy listesinin boş olduğu denetlendi.",
            "There is no proof of this result: only the published ballot list was checked to be empty.",
        )));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_on_the_terminal() {
        assert_eq!(Line::heading("Adaylar").terminal(), "Adaylar:");
        assert_eq!(
            Line::field("Boş oy", "yok").under(1).terminal(),
            "  Boş oy: yok"
        );
        assert_eq!(Line::warning("Dikkat").terminal(), "Dikkat");
    }

    #[test]
    fn numbers_in_both_languages() {
        assert_eq!(count(Lang::Tr, 0), "0");
        assert_eq!(count(Lang::Tr, 1_024), "1.024");
        assert_eq!(count(Lang::En, 1_234_567), "1,234,567");
        assert_eq!(percent(Lang::Tr, 1, 3), "%33,3");
        assert_eq!(percent(Lang::En, 2, 3), "66.7 %");
        assert_eq!(percent(Lang::Tr, 3, 3), "%100,0");
        assert_eq!(percent(Lang::Tr, 0, 0), "");
    }
}
