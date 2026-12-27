//! Numbers and amounts as people write them.

/// 1234567 as "1,234,567".
pub(super) fn with_commas(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// "1 link", "2 links".
pub(super) fn count_of(number: usize, what: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{} {what}{plural}", with_commas(number as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_readable() {
        let shown = [0, 999, 1_000, 65_113, 2_120_000_000].map(with_commas);
        assert_eq!(shown, ["0", "999", "1,000", "65,113", "2,120,000,000"]);
        assert_eq!(count_of(1, "link"), "1 link");
        assert_eq!(count_of(2_000, "node"), "2,000 nodes");
    }
}
