// SPDX-License-Identifier: MIT OR Apache-2.0

//! Decimal amounts: `0.1` ETH or `10` gwei from the configuration and the command line, as exact integers
//! (wei). No floating point is used for limits: a rounding error must not let a cost slip past a budget.

/// Decimals of ETH (1 ETH = 10^18 wei).
pub const ETH: u32 = 18;
/// Decimals of gwei (1 gwei = 10^9 wei).
pub const GWEI: u32 = 9;

/// Parses a non-negative decimal (`12`, `0.25`, `.5` is refused) with at most `decimals` fraction digits
/// into the integer `value × 10^decimals`. `None` for anything else or on overflow.
pub fn parse(text: &str, decimals: u32) -> Option<u128> {
    let (int, frac) = match text.split_once('.') {
        Some((i, f)) => (i, f),
        None => (text, ""),
    };
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if int.is_empty() || !digits(int) || !digits(frac) || frac.len() > decimals as usize {
        return None;
    }
    if text.ends_with('.') {
        return None;
    }
    let scale = 10u128.checked_pow(decimals)?;
    let whole: u128 = int.parse().ok()?;
    let mut fraction: u128 = if frac.is_empty() {
        0
    } else {
        frac.parse().ok()?
    };
    fraction = fraction.checked_mul(10u128.checked_pow(decimals - frac.len() as u32)?)?;
    whole.checked_mul(scale)?.checked_add(fraction)
}

/// `value / 10^decimals` as a decimal string with trailing zeros removed (`1500000000`, 9 → `1.5`).
pub fn format(value: u128, decimals: u32) -> String {
    let scale = 10u128.pow(decimals);
    let (whole, frac) = (value / scale, value % scale);
    if frac == 0 {
        return whole.to_string();
    }
    let frac = format!("{frac:0width$}", width = decimals as usize);
    format!("{whole}.{}", frac.trim_end_matches('0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_exactly() {
        assert_eq!(parse("0.1", ETH), Some(100_000_000_000_000_000));
        assert_eq!(parse("10", GWEI), Some(10_000_000_000));
        assert_eq!(parse("0.000000001", GWEI), Some(1));
        assert_eq!(parse("0.0000000001", GWEI), None); // more fraction digits than gwei has
        assert_eq!(parse("1.5", GWEI), Some(1_500_000_000));
        assert_eq!(parse("0", ETH), Some(0));
        for bad in ["", ".5", "5.", "-1", "1e3", "0x10", " 1", "1,5"] {
            assert_eq!(parse(bad, ETH), None, "{bad:?}");
        }
        assert_eq!(parse("999999999999999999999999", ETH), None); // overflows u128
    }

    #[test]
    fn formats_without_trailing_zeros() {
        assert_eq!(format(1_500_000_000, GWEI), "1.5");
        assert_eq!(format(100_000_000_000_000_000, ETH), "0.1");
        assert_eq!(format(7, GWEI), "0.000000007");
        assert_eq!(format(3_000_000_000, GWEI), "3");
    }
}
