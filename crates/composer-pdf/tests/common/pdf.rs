//! A minimal reader for the files this writer produces, for tests only: the
//! classic cross-reference table, object dictionaries as text, streams
//! (inflated), `ToUnicode` maps and `TJ` text. It is not a general PDF
//! parser; StrictPDF and, in the spike, Poppler's `pdftotext` are the
//! independent checks.

use std::collections::BTreeMap;

/// One indirect object: its dictionary (or other value) as text, and its
/// stream bytes as stored.
#[derive(Debug, Clone)]
pub struct Object {
    pub text: String,
    pub stream: Option<Vec<u8>>,
}

impl Object {
    /// The stream, inflated if it is Flate-compressed.
    pub fn data(&self) -> Vec<u8> {
        let raw = self.stream.clone().unwrap_or_default();
        if self.text.contains("/FlateDecode") {
            miniz_oxide::inflate::decompress_to_vec_zlib(&raw).expect("inflate")
        } else {
            raw
        }
    }

    /// The object number after `/Key`, for `/Key n 0 R`.
    pub fn reference(&self, key: &str) -> Option<u32> {
        let rest = after_key(&self.text, key)?;
        let mut parts = rest.split_whitespace();
        let number = parts.next()?.parse().ok()?;
        (parts.next()? == "0" && parts.next()?.starts_with('R')).then_some(number)
    }

    /// The token after `/Key`.
    pub fn value(&self, key: &str) -> Option<String> {
        let rest = after_key(&self.text, key)?;
        let end = rest[1..]
            .find(|c: char| c.is_whitespace() || c == '/' || c == '>' || c == '[')
            .map_or(rest.len(), |at| at + 1);
        Some(rest[..end].to_owned())
    }
}

fn after_key<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("/{key}");
    let mut from = 0;
    while let Some(at) = text[from..].find(&needle) {
        let end = from + at + needle.len();
        let next = text[end..].chars().next();
        if next.is_some_and(|c| c.is_whitespace() || c == '/' || c == '<' || c == '[' || c == '(') {
            return Some(text[end..].trim_start());
        }
        from = end;
    }
    None
}

/// All objects of a file, by number.
pub fn objects(bytes: &[u8]) -> BTreeMap<u32, Object> {
    let tail = String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(64)..]).into_owned();
    let start: usize = tail
        .split("startxref")
        .nth(1)
        .expect("startxref")
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let xref = String::from_utf8_lossy(&bytes[start..]).into_owned();
    let mut lines = xref.lines();
    assert_eq!(lines.next(), Some("xref"));
    let header = lines.next().unwrap();
    let mut parts = header.split_whitespace();
    let first: u32 = parts.next().unwrap().parse().unwrap();
    let count: u32 = parts.next().unwrap().parse().unwrap();
    let mut objects = BTreeMap::new();
    for number in first..first + count {
        let entry = lines.next().unwrap();
        if !entry.contains(" n") {
            continue;
        }
        let offset: usize = entry[..10].parse().unwrap();
        objects.insert(number, read_object(bytes, offset));
    }
    objects
}

fn read_object(bytes: &[u8], offset: usize) -> Object {
    let rest = &bytes[offset..];
    let stream_at = find(rest, b"stream\n");
    let end_at = find(rest, b"endobj").unwrap();
    match stream_at {
        Some(at) if at < end_at => {
            let text = String::from_utf8_lossy(&rest[..at]).into_owned();
            let length: usize = Object {
                text: text.clone(),
                stream: None,
            }
            .value("Length")
            .unwrap()
            .parse()
            .unwrap();
            let data = rest[at + 7..at + 7 + length].to_vec();
            Object {
                text,
                stream: Some(data),
            }
        }
        _ => Object {
            text: String::from_utf8_lossy(&rest[..end_at]).into_owned(),
            stream: None,
        },
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// The text of every `BT … ET` block, in content order, decoded through the
/// fonts' `ToUnicode` maps.
pub fn extract_runs(bytes: &[u8]) -> Vec<String> {
    let objects = objects(bytes);
    let mut runs = Vec::new();
    for object in objects.values() {
        if !object.text.contains("/Type /Page") || object.text.contains("/Type /Pages") {
            continue;
        }
        let fonts = page_fonts(&objects, object);
        let content = objects[&object.reference("Contents").unwrap()].data();
        runs.extend(text_of(&content, &fonts));
    }
    runs
}

/// Resource name → (CID → text) for the fonts of a page.
fn page_fonts(
    objects: &BTreeMap<u32, Object>,
    page: &Object,
) -> BTreeMap<String, BTreeMap<u16, String>> {
    let mut fonts = BTreeMap::new();
    let Some(font_dict) = after_key(&page.text, "Font") else {
        return fonts;
    };
    let font_dict = &font_dict[..font_dict.find(">>").unwrap()];
    let tokens: Vec<&str> = font_dict
        .trim_start_matches("<<")
        .split_whitespace()
        .collect();
    for entry in tokens.chunks(4) {
        let name = entry[0].trim_start_matches('/').to_owned();
        let number: u32 = entry[1].parse().unwrap();
        let type0 = &objects[&number];
        let cmap = objects[&type0.reference("ToUnicode").unwrap()].data();
        fonts.insert(name, parse_cmap(&String::from_utf8(cmap).unwrap()));
    }
    fonts
}

/// The `bfchar` and `bfrange` entries of a `ToUnicode` CMap.
pub fn parse_cmap(cmap: &str) -> BTreeMap<u16, String> {
    let hex = |s: &str| -> Vec<u16> {
        let s = s.trim().trim_start_matches('<').trim_end_matches('>');
        (0..s.len())
            .step_by(4)
            .map(|i| u16::from_str_radix(&s[i..i + 4], 16).unwrap())
            .collect()
    };
    let mut map = BTreeMap::new();
    let mut section = "";
    for line in cmap.lines() {
        let line = line.trim();
        if line.ends_with("beginbfchar") {
            section = "char";
            continue;
        }
        if line.ends_with("beginbfrange") {
            section = "range";
            continue;
        }
        if line.starts_with("end") {
            section = "";
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        match (section, parts.as_slice()) {
            ("char", [code, text]) => {
                map.insert(hex(code)[0], String::from_utf16(&hex(text)).unwrap());
            }
            ("range", [low, high, start]) => {
                let (low, high) = (hex(low)[0], hex(high)[0]);
                let start = hex(start);
                for (offset, code) in (low..=high).enumerate() {
                    let mut units = start.clone();
                    let last = units.len() - 1;
                    units[last] += offset as u16;
                    map.insert(code, String::from_utf16(&units).unwrap());
                }
            }
            _ => {}
        }
    }
    map
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number,
    Name(String),
    Str(Vec<u8>),
    ArrayStart,
    ArrayEnd,
    DictStart,
    DictEnd,
    Operator(String),
}

fn tokens(content: &[u8]) -> Vec<Token> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < content.len() {
        let c = content[i];
        match c {
            b' ' | b'\n' | b'\r' | b'\t' => i += 1,
            b'[' => {
                out.push(Token::ArrayStart);
                i += 1;
            }
            b']' => {
                out.push(Token::ArrayEnd);
                i += 1;
            }
            b'/' => {
                let start = i + 1;
                i = start;
                while i < content.len() && !b" \n\r\t/[]()<>".contains(&content[i]) {
                    i += 1;
                }
                out.push(Token::Name(
                    String::from_utf8_lossy(&content[start..i]).into_owned(),
                ));
            }
            b'(' => {
                let mut depth = 1;
                let mut bytes = Vec::new();
                i += 1;
                while depth > 0 {
                    let b = content[i];
                    match b {
                        b'\\' => {
                            let next = content[i + 1];
                            match next {
                                b'n' => bytes.push(b'\n'),
                                b'r' => bytes.push(b'\r'),
                                b't' => bytes.push(b'\t'),
                                b'b' => bytes.push(8),
                                b'f' => bytes.push(12),
                                b'0'..=b'7' => {
                                    let mut value = 0u32;
                                    let mut len = 0;
                                    while len < 3 && matches!(content[i + 1 + len], b'0'..=b'7') {
                                        value = value * 8 + u32::from(content[i + 1 + len] - b'0');
                                        len += 1;
                                    }
                                    bytes.push(value as u8);
                                    i += len + 1;
                                    continue;
                                }
                                other => bytes.push(other),
                            }
                            i += 2;
                        }
                        b'(' => {
                            depth += 1;
                            bytes.push(b);
                            i += 1;
                        }
                        b')' => {
                            depth -= 1;
                            if depth > 0 {
                                bytes.push(b);
                            }
                            i += 1;
                        }
                        _ => {
                            bytes.push(b);
                            i += 1;
                        }
                    }
                }
                out.push(Token::Str(bytes));
            }
            b'<' if content.get(i + 1) == Some(&b'<') => {
                out.push(Token::DictStart);
                i += 2;
            }
            b'>' if content.get(i + 1) == Some(&b'>') => {
                out.push(Token::DictEnd);
                i += 2;
            }
            b'<' => {
                let end = i + content[i..].iter().position(|&b| b == b'>').unwrap();
                let hex: Vec<u8> = content[i + 1..end]
                    .iter()
                    .copied()
                    .filter(u8::is_ascii_hexdigit)
                    .collect();
                let bytes = hex
                    .chunks(2)
                    .map(|pair| {
                        let s = std::str::from_utf8(pair).unwrap();
                        u8::from_str_radix(&format!("{s:0<2}"), 16).unwrap()
                    })
                    .collect();
                out.push(Token::Str(bytes));
                i = end + 1;
            }
            b'-' | b'+' | b'.' | b'0'..=b'9' => {
                while i < content.len() && b"-+.0123456789".contains(&content[i]) {
                    i += 1;
                }
                out.push(Token::Number);
            }
            _ => {
                let start = i;
                while i < content.len() && !b" \n\r\t/[]()<>".contains(&content[i]) {
                    i += 1;
                }
                out.push(Token::Operator(
                    String::from_utf8_lossy(&content[start..i]).into_owned(),
                ));
            }
        }
    }
    out
}

/// A PDF text string: UTF-16BE with a byte order mark, else PDFDocEncoding
/// (read as Latin-1, which agrees for the characters the tests use).
pub fn text_string(bytes: &[u8]) -> String {
    match bytes {
        [0xFE, 0xFF, rest @ ..] => {
            let units: Vec<u16> = rest
                .chunks(2)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                .collect();
            String::from_utf16(&units).unwrap()
        }
        _ => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

/// The text of each `BT … ET` block, with `/ActualText` of marked-content
/// spans replacing the text of the glyphs inside them.
fn text_of(content: &[u8], fonts: &BTreeMap<String, BTreeMap<u16, String>>) -> Vec<String> {
    let mut runs = Vec::new();
    let mut current = String::new();
    let mut font: Option<&BTreeMap<u16, String>> = None;
    let mut last_name = String::new();
    let mut array: Vec<Vec<u8>> = Vec::new();
    let mut in_array = false;
    let mut pending_actual: Option<String> = None;
    let mut actual: Option<String> = None;
    for token in tokens(content) {
        match token {
            Token::Name(name) => last_name = name,
            Token::ArrayStart => {
                in_array = true;
                array.clear();
            }
            Token::ArrayEnd => in_array = false,
            Token::Str(bytes) if in_array => array.push(bytes),
            Token::Str(bytes) if last_name == "ActualText" => {
                pending_actual = Some(text_string(&bytes));
            }
            Token::Operator(op) => match op.as_str() {
                "BT" => current.clear(),
                "ET" => runs.push(std::mem::take(&mut current)),
                "Tf" => font = fonts.get(&last_name),
                "BDC" => actual = pending_actual.take(),
                "EMC" => {
                    if let Some(text) = actual.take() {
                        current.push_str(&text);
                    }
                }
                "TJ" if actual.is_some() => {}
                "TJ" => {
                    let map = font.expect("TJ without font");
                    for string in &array {
                        for pair in string.chunks(2) {
                            let cid = u16::from_be_bytes([pair[0], pair[1]]);
                            if let Some(text) = map.get(&cid) {
                                current.push_str(text);
                            }
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    runs
}
