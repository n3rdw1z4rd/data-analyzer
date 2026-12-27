//! Finds text inside the files of a repository, like `grep`.
//!
//! [`Texts`] reads them all once and keeps them, so that every search after that is
//! quick. Lines are searched one by one, so a match never goes on on the next line.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use rayon::prelude::*;
use regex::bytes::{Regex, RegexBuilder};

use crate::File;
use crate::network::is_text;

/// Most bytes that are kept. Files that would go beyond it are left out.
const MOST_KEPT: usize = 1 << 30;
/// A file with a zero byte this early isn't text. Git goes by the same.
const LOOK_FOR_ZERO: usize = 8_000;
/// How much of a line is shown before a match, as part of it, and after it, in
/// characters.
const SHOWN: [usize; 3] = [50, 150, 150];

/// What to look for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Query {
    /// The text, or a regular expression.
    pub text: String,
    /// Capitals matter.
    pub case: bool,
    /// Only whole words.
    pub words: bool,
    /// The text is a regular expression.
    pub pattern: bool,
}

impl Query {
    /// Get ready to look for it. Fails if it's a pattern that makes no sense.
    pub fn finder(&self) -> Result<Finder, String> {
        let text = match self.pattern {
            true => self.text.clone(),
            false => regex::escape(&self.text),
        };
        let build = |text: &str| {
            let mut builder = RegexBuilder::new(text);
            builder.case_insensitive(!self.case);
            // The last line of what it says is the reason; the others point at the spot.
            builder.build().map_err(|e| {
                let why = e.to_string();
                let why = why.lines().last().unwrap_or_default().trim();
                let why = why.strip_prefix("error: ").unwrap_or(why);
                format!("That pattern doesn't work: {why}")
            })
        };
        let plain = build(&text)?;
        Ok(Finder(match self.words {
            // Half a boundary on each side, so that `$name` can be a word too.
            true => build(&format!(r"\b{{start-half}}(?:{text})\b{{end-half}}"))?,
            false => plain,
        }))
    }
}

/// A search that's ready to use.
#[derive(Clone, Debug)]
pub struct Finder(Regex);

/// A line with a match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Which line of the file it is, from 1.
    pub number: u32,
    /// What it says, or the part around the first match if it's long.
    pub text: String,
    /// Where the first match is in `text`, in bytes.
    pub found: Range<usize>,
}

/// The text files of a repository, at one moment.
#[derive(Debug, Default)]
pub struct Texts {
    /// Files by their number, and what's in them.
    texts: HashMap<u32, Vec<u8>>,
    /// How many files there are that nobody can search: they aren't text, or too
    /// large.
    pub unread: usize,
}

impl Texts {
    /// Read the files in a folder that have one of these names, which are numbered by
    /// their place. With their history, `time` is the moment to read them at, if the system
    /// can go back to it. Without, they're read from the disk.
    ///
    /// Tells `progress` how many files there are, and calls it again after every file
    /// with how many are done. If that returns `false`, nothing more is kept.
    pub fn read(
        folder: &Path,
        names: &[String],
        with_history: bool,
        time: Option<i64>,
        progress: &mut dyn FnMut(usize, usize) -> bool,
    ) -> Result<Self, String> {
        let mut source = crate::open(folder, with_history)?;
        // A plain folder has no past, and some servers take too long to ask about it.
        let has_past = with_history && source.knows_past_contents();
        let time = time.filter(|_| has_past);
        let numbers: HashMap<&str, u32> = (0u32..)
            .zip(names)
            .map(|(i, name)| (name.as_str(), i))
            .collect();
        let known = |f: &File| numbers.contains_key(f.path.as_str());
        let mut files = source.files(time)?;
        files.retain(known);
        if files.is_empty() {
            return Err("none of these files are in it".into());
        }
        let all = files.len();
        files.retain(|f| is_text(&f.path));
        let (mut texts, mut kept, mut done) = (HashMap::new(), 0, 0);
        let mut goes_on = progress(0, files.len());
        source.contents(time, &files, &mut |i, bytes| {
            done += 1;
            goes_on = goes_on && progress(done, files.len());
            let start = &bytes[..bytes.len().min(LOOK_FOR_ZERO)];
            if goes_on && !start.contains(&0) && kept + bytes.len() <= MOST_KEPT {
                kept += bytes.len();
                texts.insert(numbers[files[i].path.as_str()], bytes);
            }
        })?;
        let unread = all - texts.len();
        Ok(Self { texts, unread })
    }

    /// How many lines have a match, for each file with any, by its number. Stops early
    /// once `goes_on` returns `false`.
    pub fn count(&self, finder: &Finder, goes_on: impl Fn() -> bool + Sync) -> Vec<(u32, u32)> {
        let count = |(&file, bytes): (&u32, &Vec<u8>)| {
            if !goes_on() {
                return None;
            }
            let lines = lines_of(bytes).filter(|l| finder.0.is_match(l)).count();
            (lines > 0).then_some((file, lines as u32))
        };
        let mut found: Vec<(u32, u32)> = self.texts.par_iter().filter_map(count).collect();
        found.sort_unstable();
        found
    }

    /// The first lines of a file that have a match, `most` at most.
    pub fn lines(&self, finder: &Finder, file: u32, most: usize) -> Vec<Line> {
        let Some(bytes) = self.texts.get(&file) else {
            return Vec::new();
        };
        let line = |(number, line): (u32, &[u8])| {
            let found = finder.0.find(line)?;
            Some(shorten(number, line, found.range()))
        };
        (1u32..)
            .zip(lines_of(bytes))
            .filter_map(line)
            .take(most)
            .collect()
    }
}

/// The lines of a file, without their ends.
fn lines_of(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    let is_empty = bytes.is_empty();
    // The end of the last line doesn't begin another one.
    let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let lines = bytes.split(|b| *b == b'\n');
    // Nothing at all isn't an empty line.
    let lines = lines.take(if is_empty { 0 } else { usize::MAX });
    lines.map(|l| l.strip_suffix(b"\r").unwrap_or(l))
}

/// Leave out what's far from a match, and the space at the start of the line.
fn shorten(number: u32, line: &[u8], found: Range<usize>) -> Line {
    let text = |part: &[u8]| String::from_utf8_lossy(part).into_owned();
    let [most_before, most_found, most_after] = SHOWN;
    // Some characters of the end, or of the start.
    let cut = |part: String, most: usize| match part.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", &part[..at]),
        None => part,
    };
    let before = text(&line[..found.start]);
    let before = before.trim_start();
    let before = match before.chars().count().checked_sub(most_before + 1) {
        Some(more) => {
            let rest: String = before.chars().skip(more + 1).collect();
            format!("…{rest}")
        }
        None => before.to_string(),
    };
    let middle = cut(text(&line[found.clone()]), most_found);
    let after = cut(text(&line[found.end..]), most_after);
    Line {
        number,
        found: before.len()..before.len() + middle.len(),
        text: before + &middle + after.trim_end(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(text: &str) -> Query {
        Query {
            text: text.into(),
            ..Query::default()
        }
    }

    /// The numbers of the lines with a match.
    fn find(query: &Query, inside: &str) -> Vec<u32> {
        let texts = Texts {
            texts: HashMap::from([(7, inside.as_bytes().to_vec())]),
            unread: 0,
        };
        let finder = query.finder().unwrap();
        let lines = texts.lines(&finder, 7, 100);
        let counts = texts.count(&finder, || true);
        let count = counts.first().map_or(0, |c| c.1);
        assert_eq!(lines.len() as u32, count);
        lines.iter().map(|l| l.number).collect()
    }

    #[test]
    fn finds_lines_by_text_words_and_patterns() {
        let inside = "let cost = a.b;\r\nCOST\ncosts\n\n$cost\naxb";
        assert_eq!(find(&query("cost"), inside), [1, 2, 3, 5]);
        let with = |f: fn(&mut Query), text| {
            let mut query = query(text);
            f(&mut query);
            find(&query, inside)
        };
        assert_eq!(with(|q| q.case = true, "cost"), [1, 3, 5]);
        assert_eq!(with(|q| q.words = true, "cost"), [1, 2, 5]);
        assert_eq!(with(|q| q.words = true, "$cost"), [5]);
        // A dot is only a dot, unless it's a pattern.
        assert_eq!(find(&query("a.b"), inside), [1]);
        assert_eq!(with(|q| q.pattern = true, "a.b"), [1, 6]);
        // Ends of lines count, without what Windows puts there.
        assert_eq!(with(|q| q.pattern = true, "b;$"), [1]);
        assert_eq!(with(|q| q.pattern = true, "^$"), [4]);
        assert_eq!(with(|q| q.pattern = true, r"costs\s+\$"), [0u32; 0]);
        let mut any = query("$");
        any.pattern = true;
        assert_eq!(find(&any, ""), [0u32; 0]);
        assert_eq!(find(&any, "\n"), [1]);
        assert_eq!(find(&any, "a\n\nb"), [1, 2, 3]);
    }

    #[test]
    fn says_what_is_wrong_with_a_pattern() {
        let mut broken = query("(a");
        assert!(broken.finder().is_ok());
        broken.pattern = true;
        let why = broken.finder().unwrap_err();
        assert_eq!(why, "That pattern doesn't work: unclosed group");
        // Not made whole by what's put around it.
        (broken.text, broken.words) = ("a)|(b".into(), true);
        assert!(broken.finder().is_err());
    }

    #[test]
    fn shows_the_part_around_a_match() {
        let line = "  let x = 1;";
        let short = shorten(3, line.as_bytes(), 6..7);
        assert_eq!((short.number, &*short.text), (3, "let x = 1;"));
        assert_eq!(&short.text[short.found], "x");

        let long = format!("{}needle{}", "é".repeat(90), "ü".repeat(400));
        let at = long.find("needle").unwrap();
        let long = shorten(1, long.as_bytes(), at..at + 6);
        assert_eq!(&long.text[long.found.clone()], "needle");
        assert!(long.text.starts_with("…éé") && long.text.ends_with("üü…"));
        assert_eq!(long.text.chars().count(), 1 + 50 + 6 + 150 + 1);
        // Not proper text, and it doesn't break.
        assert_eq!(shorten(1, b"\xff\xfeab", 2..4).text, "\u{fffd}\u{fffd}ab");
    }
}
