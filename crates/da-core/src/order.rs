//! The order that people expect names in.

use std::cmp::Ordering;

/// Order text the way people do: "v9" before "v10".
pub fn natural(a: &str, b: &str) -> Ordering {
    // Cut into runs of digits and runs of anything else.
    fn parts(text: &str) -> impl Iterator<Item = &str> {
        text.as_bytes()
            .chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit())
            .scan(0, move |at, run| {
                let start = *at;
                *at += run.len();
                Some(&text[start..*at])
            })
    }
    let number = |part: &str| part.parse::<u128>().ok();
    for (a, b) in parts(a).zip(parts(b)) {
        let order = match (number(a), number(b)) {
            (Some(x), Some(y)) => x.cmp(&y),
            _ => a.cmp(b),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    // One goes on where the other ends, or they differ only in zeros: 01 and 1.
    parts(a).count().cmp(&parts(b).count()).then(a.cmp(b))
}

/// The same for lists to choose from, where capital letters make no difference.
pub fn alphabetical(a: &str, b: &str) -> Ordering {
    natural(&a.to_lowercase(), &b.to_lowercase()).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_alphabetical() {
        let mut all = [
            "string10",
            "XY",
            "string2 x",
            "all",
            "Zoo",
            "string2",
            "INT",
        ];
        all.sort_by(|a, b| alphabetical(a, b));
        let expected = [
            "all",
            "INT",
            "string2",
            "string2 x",
            "string10",
            "XY",
            "Zoo",
        ];
        assert_eq!(all, expected);
    }
}
