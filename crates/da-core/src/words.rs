//! Compact lists of text. A million small strings of their own take several times the
//! room of the text in them, and are slow to walk through.

use std::collections::HashMap;
use std::ops::Index;

/// A list of texts, stored one after the other in a single piece of memory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Texts {
    text: String,
    /// Where each one ends. It starts where the one before it ends.
    ends: Vec<usize>,
}

impl Texts {
    /// Add one at the end.
    pub fn push(&mut self, text: &str) {
        self.text.push_str(text);
        self.ends.push(self.text.len());
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// All of them, in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &str> + Clone {
        (0..self.len()).map(|i| &self[i])
    }
}

// Rust: this is what makes `texts[3]` work.
impl Index<usize> for Texts {
    type Output = str;

    fn index(&self, i: usize) -> &str {
        let start = if i == 0 { 0 } else { self.ends[i - 1] };
        &self.text[start..self.ends[i]]
    }
}

// Rust: this is what lets `collect` make one, from `&str`s as well as `String`s.
impl<T: AsRef<str>> FromIterator<T> for Texts {
    fn from_iter<I: IntoIterator<Item = T>>(texts: I) -> Self {
        let mut all = Self::default();
        texts.into_iter().for_each(|t| all.push(t.as_ref()));
        all
    }
}

/// One text per row, where rows often have the same one. Each different text is kept
/// once, and rows only have its number. Questions about the text can then be asked once
/// for each different one, instead of for every row.
#[derive(Clone, Debug, Default)]
pub struct Words {
    /// The different ones. Some may no longer be in any row.
    different: Texts,
    /// Each row's place in those.
    rows: Vec<u32>,
}

impl Words {
    /// Empty text in every row.
    pub fn blank(rows: usize) -> Self {
        Self {
            different: [""].into_iter().collect(),
            rows: vec![0; rows],
        }
    }

    /// How many rows there are.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether there are no rows.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The text of every row, in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &str> + Clone {
        self.rows.iter().map(|&w| &self.different[w as usize])
    }

    /// The different texts, in order of appearance. Some may not be in any row.
    pub fn different(&self) -> &Texts {
        &self.different
    }

    /// Each row's place in [`different`](Self::different).
    pub fn places(&self) -> &[u32] {
        &self.rows
    }

    /// Answer something about every row's text, asking once for each different one.
    pub fn map<T: Copy>(&self, answer: impl Fn(&str) -> T) -> Vec<T> {
        let answers: Vec<T> = self.different.iter().map(answer).collect();
        self.rows.iter().map(|&w| answers[w as usize]).collect()
    }

    /// How many rows have each of the [`different`](Self::different) texts.
    pub fn counts(&self) -> Vec<usize> {
        let mut counts = vec![0; self.different.len()];
        self.rows.iter().for_each(|&w| counts[w as usize] += 1);
        counts
    }

    /// The texts that rows have and how many have them, commonest first, then from A
    /// to Z. Without the empty one.
    pub fn commonest(&self) -> Vec<(&str, usize)> {
        let all = self.different.iter().zip(self.counts());
        let mut used: Vec<_> = all.filter(|(t, n)| !t.is_empty() && *n > 0).collect();
        used.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        used
    }

    /// Take some rows from another list.
    pub fn copy_from(&mut self, other: &Self, rows: &[u32]) {
        let known = self.different.iter().zip(0u32..);
        let known: HashMap<&str, u32> = known.collect();
        // Where each of the other's texts is in this one, if it's here already.
        let mut places: Vec<Option<u32>> = other
            .different
            .iter()
            .map(|t| known.get(t).copied())
            .collect();
        for &row in rows {
            let theirs = other.rows[row as usize] as usize;
            self.rows[row as usize] = *places[theirs].get_or_insert_with(|| {
                self.different.push(&other.different[theirs]);
                self.different.len() as u32 - 1
            });
        }
    }

    /// Empty all rows except those to `keep`.
    pub fn keep(&mut self, keep: &[bool]) {
        let blank = self.different.iter().position(str::is_empty);
        let blank = blank.unwrap_or_else(|| {
            self.different.push("");
            self.different.len() - 1
        }) as u32;
        let gone = self.rows.iter_mut().zip(keep).filter(|(_, keep)| !**keep);
        gone.for_each(|(row, _)| *row = blank);
    }
}

impl Index<usize> for Words {
    type Output = str;

    fn index(&self, row: usize) -> &str {
        &self.different[self.rows[row] as usize]
    }
}

/// They're the same if every row is, however they came about.
impl PartialEq for Words {
    fn eq(&self, other: &Self) -> bool {
        self.iter().eq(other.iter())
    }
}

impl From<&Texts> for Words {
    fn from(texts: &Texts) -> Self {
        let mut different = Texts::default();
        let mut places: HashMap<&str, u32> = HashMap::new();
        let place = |text| {
            *places.entry(text).or_insert_with(|| {
                different.push(text);
                different.len() as u32 - 1
            })
        };
        let rows = texts.iter().map(place).collect();
        different.text.shrink_to_fit();
        different.ends.shrink_to_fit();
        Self { different, rows }
    }
}

impl<T: AsRef<str>> From<Vec<T>> for Words {
    fn from(texts: Vec<T>) -> Self {
        texts.iter().collect()
    }
}

impl<T: AsRef<str>> FromIterator<T> for Words {
    fn from_iter<I: IntoIterator<Item = T>>(texts: I) -> Self {
        Self::from(&texts.into_iter().collect::<Texts>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_read_as_they_were_written() {
        let texts = ["b", "", "Ærø", "b", "a", ""];
        let words: Words = texts.into_iter().collect();
        assert!(words.iter().eq(texts));
        assert_eq!((&words[2], words.len()), ("Ærø", 6));
        // Each once.
        assert!(words.different().iter().eq(["b", "", "Ærø", "a"]));
        assert_eq!(words.places(), [0, 1, 2, 0, 3, 1]);
        assert_eq!(words.map(str::len), [1, 0, 5, 1, 1, 0]);
        assert_eq!(words.commonest(), [("b", 2), ("a", 1), ("Ærø", 1)]);
        assert!(Words::blank(2).iter().eq(["", ""]));
        assert!(Words::default().is_empty());
    }

    #[test]
    fn rows_can_be_emptied_and_replaced() {
        let words = |texts: [&str; 4]| -> Words { texts.into_iter().collect() };
        let mut some = words(["a", "b", "c", "b"]);
        some.keep(&[true, false, true, true]);
        assert_eq!(some, words(["a", "", "c", "b"]));
        some.keep(&[true, true, false, false]);
        assert_eq!(some.commonest(), [("a", 1)], "what's gone isn't counted");
        some.copy_from(&words(["x", "y", "a", "y"]), &[1, 2, 3]);
        assert_eq!(some, words(["a", "y", "a", "y"]));
        // Nothing is kept twice, or it would be counted apart.
        assert_eq!(some.commonest(), [("a", 2), ("y", 2)]);
    }
}
