//! Goes through XML piece by piece, for the readers of files that are made of it.

use quick_xml::Reader;
use quick_xml::escape::unescape;
use quick_xml::events::{BytesStart, Event};

/// Nobody nests things deeper than this on purpose.
const MAX_DEPTH: usize = 1_000;

/// An element's attributes, without the prefixes of their names.
#[derive(Debug, Default)]
pub(crate) struct Attributes(Vec<(String, String)>);

impl Attributes {
    /// An attribute's value, if it's there.
    pub fn get(&self, name: &str) -> Option<&str> {
        let found = self.0.iter().find(|(n, _)| n == name);
        found.map(|(_, value)| value.as_str())
    }
}

/// Something in the file. Names come without their prefix: `viz:size` is `size`.
pub(crate) enum Piece<'a> {
    /// An element begins.
    Open(&'a str, &'a Attributes),
    /// It ends. With the text that was in it, but not in others inside.
    Close(&'a str, &'a str),
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Turn "&lt;" and the like into what they stand for. Anything the file makes up
/// itself stays as it is: such things can be made to grow without end.
fn plain(text: String) -> String {
    match unescape(&text) {
        Ok(plain) => plain.into_owned(),
        Err(_) => text,
    }
}

fn attributes(element: &BytesStart) -> Attributes {
    let one = |a: quick_xml::events::attributes::Attribute| {
        let name = text(a.key.local_name().as_ref());
        (name, plain(text(&a.value)))
    };
    Attributes(element.attributes().flatten().map(one).collect())
}

/// Go through a file, calling `see` for each piece in order.
pub(crate) fn read(
    xml: &str,
    mut see: impl FnMut(Piece) -> Result<(), String>,
) -> Result<(), String> {
    let mut reader = Reader::from_str(xml);
    let mut open: Vec<(String, String)> = Vec::new();
    loop {
        let event = reader.read_event().map_err(|e| {
            let at = reader.error_position() as usize;
            let line = 1 + xml.bytes().take(at).filter(|b| *b == b'\n').count();
            format!("line {line} isn't valid XML: {e}")
        })?;
        match event {
            Event::Start(e) => {
                let name = text(e.local_name().as_ref());
                see(Piece::Open(&name, &attributes(&e)))?;
                open.push((name, String::new()));
                if open.len() > MAX_DEPTH {
                    return Err("it's nested too deeply".into());
                }
            }
            Event::Empty(e) => {
                let name = text(e.local_name().as_ref());
                see(Piece::Open(&name, &attributes(&e)))?;
                see(Piece::Close(&name, ""))?;
            }
            Event::Text(t) => {
                if let Some(last) = open.last_mut() {
                    last.1 += &text(&t);
                }
            }
            Event::CData(t) => {
                if let Some(last) = open.last_mut() {
                    last.1 += &text(&t);
                }
            }
            // "&lt;" and the like come by themselves.
            Event::GeneralRef(r) => {
                if let Some(last) = open.last_mut() {
                    last.1 += &plain(format!("&{};", text(&r)));
                }
            }
            Event::End(_) => {
                if let Some((name, inside)) = open.pop() {
                    see(Piece::Close(&name, &inside))?;
                }
            }
            Event::Eof if open.is_empty() => return Ok(()),
            Event::Eof => return Err("the file stops in the middle".into()),
            _ => {}
        }
    }
}
