// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the administration reads before it signs: every field of the signed content, in words. Text that
//! came from outside is printed through [`clean`].

use zk_pqc_voting_verifier_cli::NO_BALLOTS;
use zkv_api::images::{CandidateImage, ImageType};
use zkv_core::manifest::Manifest;
use zkv_core::statement::ElectionResult;

use crate::keyfile::fingerprint;
use crate::text::{Lang, clean, duration, time};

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
pub fn manifest(lang: Lang, m: &Manifest, images: &[CandidateImage]) -> Vec<String> {
    let mut out = Vec::new();
    let mut say = |line: String| out.push(line);
    say(format!(
        "{}: {}",
        lang.pick("Oylama", "Election"),
        clean(&m.name)
    ));
    say(format!(
        "{}: {}",
        lang.pick("Kimlik", "Id"),
        m.election_id.to_hex()
    ));
    say(lang.pick("Adaylar:", "Candidates:").into());
    for c in &m.candidates {
        say(format!("  {}. {}", c.number, clean(&c.name)));
        if !c.description.is_empty() {
            say(format!("     {}", clean(&c.description)));
        }
        say(format!("     {}", picture(lang, c.number, c.image, images)));
    }
    say(format!(
        "{}: {}",
        lang.pick("Boş oy", "Blank vote"),
        if m.blank_vote {
            lang.pick("var (son seçenek)", "yes (the last choice)")
        } else {
            lang.pick("yok", "no")
        }
    ));
    say(voters(lang, m));
    let s = &m.schedule;
    say(lang
        .pick(
            "Takvim (Türkiye saati, UTC+3):",
            "Schedule (Türkiye time, UTC+3):",
        )
        .into());
    say(format!(
        "  {}: {}",
        lang.pick("Kayıt kesimi", "Registration cutoff"),
        time(s.registration_cutoff)
    ));
    for (what, from, to) in [
        (
            lang.pick("Hazırlık", "Preparation"),
            s.preparation_start,
            s.preparation_end,
        ),
        (lang.pick("Oylama", "Voting"), s.voting_start, s.voting_end),
    ] {
        say(format!(
            "  {what}: {} – {} ({})",
            time(from),
            time(to),
            duration(lang, to.saturating_sub(from))
        ));
    }
    let most = count(lang, 1u64 << m.tree_depth.min(63));
    say(match lang {
        Lang::Tr => format!("Ağaç derinliği: {} (en çok {most} seçmen)", m.tree_depth),
        Lang::En => format!("Tree depth: {} (at most {most} voters)", m.tree_depth),
    });
    say(format!(
        "{}: {}",
        lang.pick("Grup ispatı başına oy", "Ballots per group proof"),
        m.group_size
    ));
    say(format!(
        "Ethereum: {} (chain id {}), {} {}",
        m.ethereum.profile.as_str(),
        m.ethereum.chain_id,
        lang.pick("kurumun hesabı", "the institution's account"),
        m.ethereum.institution_address
    ));
    for c in &m.ethereum.contracts {
        say(format!("  {}: {}", clean(&c.name), c.address));
    }
    say(format!(
        "Arweave: {}, {} {}",
        m.arweave.profile.as_str(),
        lang.pick("yayıncı", "publisher"),
        m.arweave.publisher
    ));
    say(lang
        .pick(
            "Anahtarlar (SHA-256; bu bilgisayarın ayarlarındakilerle aynı):",
            "Keys (SHA-256; the same as in this computer's settings):",
        )
        .into());
    for (who, key) in [
        ("e-Devlet", &m.keys.e_devlet),
        (lang.pick("Yönetim", "Administration"), &m.keys.admin),
        (
            lang.pick("Oylama sunucusu", "Voting server"),
            &m.keys.server,
        ),
    ] {
        say(format!("  {who}: {}", fingerprint(key)));
    }
    out
}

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
    format!("{}: {age}; {where_}", lang.pick("Seçmenler", "Voters"))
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
pub fn result(lang: Lang, m: &Manifest, r: &ElectionResult) -> Vec<String> {
    let mut out = vec![
        format!("{}: {}", lang.pick("Oylama", "Election"), clean(&m.name)),
        format!("{}: {}", lang.pick("Kimlik", "Id"), m.election_id.to_hex()),
        format!(
            "{}: {}",
            lang.pick("Uygun seçmen", "Eligible voters"),
            count(lang, r.eligible.into())
        ),
        format!(
            "{}: {}",
            lang.pick("Hazırlanan seçmen", "Prepared voters"),
            count(lang, r.commitments.into())
        ),
        format!(
            "{}: {}",
            lang.pick("Geçerli oy", "Valid votes"),
            count(lang, r.valid_ballots.into())
        ),
    ];
    for (name, votes) in choices(lang, m).into_iter().zip(&r.tally) {
        out.push(format!(
            "  {name}: {} {}",
            count(lang, (*votes).into()),
            percent(lang, *votes, r.valid_ballots)
        ));
    }
    if r.is_empty() {
        out.push(NO_BALLOTS.into());
        out.push(
            lang.pick(
                "Bu sonucun ispatı yoktur: yalnızca yayımlanan oy listesinin boş olduğu denetlendi.",
                "There is no proof of this result: only the published ballot list was checked to be empty.",
            )
            .into(),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
