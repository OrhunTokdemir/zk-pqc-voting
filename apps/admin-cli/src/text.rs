// SPDX-License-Identifier: MIT OR Apache-2.0

//! The tool's two languages, and text made safe and readable for the terminal.

/// The language of the messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Tr,
    En,
}

impl Lang {
    /// `tr` or `en`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "tr" => Some(Self::Tr),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    /// From the `LANG` variable: Turkish for `tr…`, English otherwise.
    pub fn from_env(lang: Option<&str>) -> Self {
        match lang {
            Some(l) if l.starts_with("tr") => Self::Tr,
            _ => Self::En,
        }
    }

    /// The text in this language. Both stand side by side where they are used.
    pub const fn pick<'a>(self, tr: &'a str, en: &'a str) -> &'a str {
        match self {
            Self::Tr => tr,
            Self::En => en,
        }
    }

    /// What must be typed before anything is signed.
    pub const fn confirmation_word(self) -> &'static str {
        self.pick("ONAYLA", "SIGN")
    }
}

/// Text from outside (a candidate's name, a server's message) as it may be printed: a line break becomes
/// `⏎`, and every other character that moves the cursor, hides text or changes its direction is written as
/// its code. Without this, a name could overwrite or reorder what the administration reads before signing.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let invisible = matches!(c,
            '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{E0000}'..='\u{E007F}');
        if c == '\n' {
            out.push_str(" ⏎ ");
        } else if c.is_control() || invisible {
            out.push_str(&format!("<U+{:04X}>", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

/// Türkiye's clock, all year round (UTC+3 since 2016).
const TURKEY_OFFSET: i64 = 3 * 3600;

/// A Unix time as `2027-01-15 11:00:00` in Türkiye's time.
pub fn time(unix: u64) -> String {
    let Some(t) = i64::try_from(unix)
        .ok()
        .and_then(|t| t.checked_add(TURKEY_OFFSET))
        .filter(|t| *t < 253_402_300_800)
    else {
        return format!("{unix} s");
    };
    let (days, secs) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // Days since 1970-01-01 to a date of the Gregorian calendar (H. Hinnant, "chrono-Compatible Low-Level
    // Date Algorithms", civil_from_days): years counted from March 1, so a leap day is a year's last.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

/// Seconds as `2 d 03:04:05`, `03:04:05`.
pub fn duration(lang: Lang, secs: u64) -> String {
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let clock = format!("{:02}:{:02}:{:02}", rest / 3600, rest / 60 % 60, rest % 60);
    match days {
        0 => clock,
        _ => format!("{days} {} {clock}", lang.pick("gün", "d")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_in_turkeys_time() {
        // Checked with GNU date (TZ=Etc/GMT-3: UTC+3 all year).
        assert_eq!(time(1_800_000_000), "2027-01-15 11:00:00");
        assert_eq!(time(1_709_164_799), "2024-02-29 02:59:59");
        assert_eq!(time(951_868_800), "2000-03-01 03:00:00");
        assert_eq!(time(1_735_678_800), "2025-01-01 00:00:00");
        assert_eq!(time(u64::MAX), format!("{} s", u64::MAX));
        assert_eq!(duration(Lang::Tr, 86_400 + 3_661), "1 gün 01:01:01");
        assert_eq!(duration(Lang::En, 59), "00:00:59");
    }

    #[test]
    fn foreign_text_cannot_steer_the_terminal() {
        assert_eq!(clean("Ayşe Yılmaz 😺"), "Ayşe Yılmaz 😺");
        assert_eq!(clean("a\nb"), "a ⏎ b");
        // An escape sequence, a carriage return, a right-to-left override, a zero-width space.
        assert_eq!(clean("\u{1b}[2K\rx"), "<U+001B>[2K<U+000D>x");
        assert_eq!(clean("\u{202E}abc\u{200B}"), "<U+202E>abc<U+200B>");
    }

    #[test]
    fn languages() {
        assert_eq!(Lang::from_env(Some("tr_TR.UTF-8")), Lang::Tr);
        assert_eq!(Lang::from_env(Some("de_DE")), Lang::En);
        assert_eq!(Lang::from_env(None), Lang::En);
        assert_eq!(Lang::parse("fr"), None);
        assert_ne!(Lang::Tr.confirmation_word(), Lang::En.confirmation_word());
    }
}
