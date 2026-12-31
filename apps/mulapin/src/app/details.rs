//! Lines in lists of details: what each is called, with an example of what's in it.

use std::fmt::Write;

use da_core::Column;
use eframe::egui;

/// Longest example, in characters.
const MOST: usize = 24;
/// Names longer than this don't push the examples of all others aside.
const WIDEST: usize = 28;

/// How wide names are, so that the examples after them line up.
pub(super) fn widest(columns: &[Column]) -> usize {
    let widths = columns.iter().map(|c| c.name.chars().count());
    widths.filter(|&w| w <= WIDEST).max().unwrap_or(0)
}

/// The start of a long name.
pub(super) fn cut(name: &str, most: usize) -> String {
    match name.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", name[..end].trim_end()),
        None => name.into(),
    }
}

/// Text on one line, cut short if it's long.
pub(super) fn shorten(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().take(MOST).collect();
    let line = words.join(" ");
    if line.chars().count() <= MOST {
        return line;
    }
    let start: String = line.chars().take(MOST - 1).collect();
    format!("{}…", start.trim_end())
}

/// One line of a list, with the example in a weaker color. Returns whether something
/// else was chosen by clicking it.
pub(super) fn line(
    ui: &mut egui::Ui,
    is_chosen: bool,
    name: &str,
    example: Option<String>,
    widest: usize,
) -> bool {
    let example = example.map(|text| shorten(&text)).filter(|e| !e.is_empty());
    let Some(example) = example else {
        return ui.selectable_label(is_chosen, name).clicked() && !is_chosen;
    };
    let font = egui::TextStyle::Button.resolve(ui.style());
    let plain = |color| egui::TextFormat::simple(font.clone(), color);
    // This one gets the color of the button, which changes when it's chosen.
    let strong = plain(egui::Color32::PLACEHOLDER);
    let weak = plain(if is_chosen {
        egui::Color32::from_gray(200)
    } else {
        ui.visuals().weak_text_color()
    });
    let mut text = egui::text::LayoutJob::default();
    let mut title = String::new();
    // Rust: writing to a `String` can't fail.
    let _ = write!(title, "{name:<widest$}  ");
    text.append(&title, 0.0, strong);
    text.append(&example, 0.0, weak);
    ui.selectable_label(is_chosen, text).clicked() && !is_chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_fit_on_a_short_line() {
        assert_eq!(shorten("Point(1, 2)"), "Point(1, 2)");
        assert_eq!(shorten(" two\n lines\t"), "two lines");
        let long = shorten("-122.33211234567891, 47.60621234");
        assert_eq!(long.chars().count(), MOST);
        assert!(long.starts_with("-122.33") && long.ends_with('…'));
        // Characters, not bytes.
        assert_eq!(shorten(&"é".repeat(MOST)), "é".repeat(MOST));
    }
}
