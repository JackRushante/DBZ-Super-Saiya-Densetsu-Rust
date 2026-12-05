//! How a battle power is written (`docs/mods/free-progression.md`, "The displays"): the whole number with thousands separators
//! up to 999,999,999, and above it one decimal and a suffix (`1.8B`, `12.4T`, then `Q`). Shared by the HD screens and by the
//! hooks that draw the numbers in the original's windows (`ssd_game::mods::wide_numbers`).

/// The largest number written whole.
pub const WHOLE_MAX: u64 = 999_999_999;

/// `value` with a comma between each group of three digits, as the game's text writes it.
#[must_use]
pub fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// A battle power as the screens write it: [`grouped`] up to [`WHOLE_MAX`], else the number in billions (`B`), trillions (`T`)
/// or quadrillions (`Q`) with one decimal. The decimal is cut, not rounded, so that a power never reads as one it has not
/// reached.
#[must_use]
pub fn bp_text(value: u64) -> String {
    if value <= WHOLE_MAX {
        return grouped(value);
    }
    let (unit, suffix) = match value {
        v if v < 1_000_000_000_000 => (1_000_000_000, 'B'),
        v if v < 1_000_000_000_000_000 => (1_000_000_000_000, 'T'),
        _ => (1_000_000_000_000_000_u64, 'Q'),
    };
    let tenths = value / (unit / 10);
    format!("{}.{}{suffix}", grouped(tenths / 10), tenths % 10)
}

/// A battle power where there is no room for [`bp_text`]: under a thousand millions in millions with one decimal ("25.7M",
/// cut as there), from then on as [`bp_text`] has it. Meant for a power of a million or more.
#[must_use]
pub fn bp_short_text(value: u64) -> String {
    if value < 1_000_000_000 {
        format!("{}.{}M", value / 1_000_000, value / 100_000 % 10)
    } else {
        bp_text(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_up_to_999_999_999_is_whole_with_separators() {
        for (value, text) in [
            (0, "0"),
            (999, "999"),
            (1_000, "1,000"),
            (260_090, "260,090"),
            (52_482_334, "52,482,334"),
            (999_999_999, "999,999,999"),
        ] {
            assert_eq!(bp_text(value), text);
        }
    }

    #[test]
    fn above_it_one_decimal_and_a_suffix_never_rounded_up() {
        for (value, text) in [
            (1_000_000_000, "1.0B"),
            (1_872_038_440, "1.8B"),
            (999_999_999_999, "999.9B"),
            (1_000_000_000_000, "1.0T"),
            (12_499_999_999_999, "12.4T"),
            ((1 << 40) - 1, "1.0T"),
            (1_000_000_000_000_000, "1.0Q"),
            (u64::MAX, "18,446.7Q"),
        ] {
            assert_eq!(bp_text(value), text);
        }
    }
}
