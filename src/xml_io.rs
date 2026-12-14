//! Pure Rust `std` XML 1.0 DOM parser and writer.

use std::fmt::Write as _;

pub const MAX_XML_BYTES: usize = 32 * 1024 * 1024;
const MAX_XML_DEPTH: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmlNode {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<XmlNode>,
}

impl XmlNode {
    pub fn new(tag: impl Into<String>) -> Self {
        Self {
            tag: tag.into(),
            attrs: Vec::new(),
            text: String::new(),
            children: Vec::new(),
        }
    }

    pub fn with_attr(mut self, k: impl Into<String>, v: impl Into<String>) -> Self {
        self.set_attr(k, v);
        self
    }

    pub fn set_attr(&mut self, k: impl Into<String>, v: impl Into<String>) {
        let k = k.into();
        let v = v.into();
        if let Some((_, existing)) = self.attrs.iter_mut().find(|(ak, _)| ak == &k) {
            *existing = v;
        } else {
            self.attrs.push((k, v));
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn child(&self, tag: &str) -> Option<&XmlNode> {
        self.children.iter().find(|c| c.tag == tag)
    }

    pub fn children_named<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a XmlNode> {
        self.children.iter().filter(move |c| c.tag == tag)
    }

    pub fn child_text(&self, tag: &str) -> Option<&str> {
        self.child(tag).map(|c| c.text.as_str())
    }

    /// Depth-first search for the first descendant (or self) matching `tag`.
    pub fn find(&self, tag: &str) -> Option<&XmlNode> {
        if self.tag == tag {
            return Some(self);
        }
        for c in &self.children {
            if let Some(found) = c.find(tag) {
                return Some(found);
            }
        }
        None
    }

    /// Depth-first search for all descendants (including self if matching) with `tag`.
    pub fn find_all<'a>(&'a self, tag: &str) -> Vec<&'a XmlNode> {
        let mut out = Vec::new();
        self.collect_all(tag, &mut out);
        out
    }

    fn collect_all<'a>(&'a self, tag: &str, out: &mut Vec<&'a XmlNode>) {
        if self.tag == tag {
            out.push(self);
        }
        for c in &self.children {
            c.collect_all(tag, out);
        }
    }

    /// Find all nodes matching a relative child tag path (e.g. `&["Wheels", "Wheel"]`).
    pub fn find_path<'a>(&'a self, path: &[&str]) -> Vec<&'a XmlNode> {
        let mut current = vec![self];
        for &seg in path {
            let mut next = Vec::new();
            for node in current {
                for c in &node.children {
                    if c.tag == seg {
                        next.push(c);
                    }
                }
            }
            current = next;
        }
        current
    }

    pub fn to_xml_document(&self) -> String {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        self.write_indented(0, &mut out);
        out
    }

    pub fn write_indented(&self, indent: usize, out: &mut String) {
        for _ in 0..indent {
            out.push_str("  ");
        }
        out.push('<');
        out.push_str(&self.tag);
        for (k, v) in &self.attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            escape_attr(v, out);
            out.push('"');
        }
        let has_text = !self.text.is_empty();
        if self.children.is_empty() && !has_text {
            out.push_str("/>\n");
            return;
        }
        out.push('>');
        if self.children.is_empty() {
            escape_text(&self.text, out);
            let _ = writeln!(out, "</{}>", self.tag);
        } else {
            out.push('\n');
            if has_text {
                for _ in 0..=indent {
                    out.push_str("  ");
                }
                escape_text(&self.text, out);
                out.push('\n');
            }
            for c in &self.children {
                c.write_indented(indent + 1, out);
            }
            for _ in 0..indent {
                out.push_str("  ");
            }
            let _ = writeln!(out, "</{}>", self.tag);
        }
    }
}

pub fn decode_xml_bytes(data: &[u8]) -> Result<String, String> {
    if data.len() > MAX_XML_BYTES {
        return Err("The XML document exceeds the import limit.".to_string());
    }
    let slice = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
    match std::str::from_utf8(slice) {
        Ok(s) => Ok(s.to_owned()),
        Err(_) => Ok(decode_cp1252(slice)),
    }
}

pub fn decode_cp1252(bytes: &[u8]) -> String {
    const CP1252_80_9F: [char; 32] = [
        '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}',
        '\u{017D}', '\u{FFFD}', '\u{FFFD}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}',
        '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
    ];
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b < 0x80 {
            out.push(b as char);
        } else if b <= 0x9F {
            out.push(CP1252_80_9F[(b - 0x80) as usize]);
        } else {
            out.push(b as char);
        }
    }
    out
}

pub fn parse_bytes(data: &[u8]) -> Result<XmlNode, String> {
    let text = decode_xml_bytes(data)?;
    parse_str(&text)
}

pub fn parse_str(input: &str) -> Result<XmlNode, String> {
    let mut p = Parser {
        s: input.as_bytes(),
        pos: 0,
    };
    p.parse_root()
}

struct Parser<'a> {
    s: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.s.len() && self.s[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn starts_with(&self, pat: &[u8]) -> bool {
        self.s.get(self.pos..self.pos + pat.len()) == Some(pat)
    }

    fn skip_misc(&mut self) -> Result<(), String> {
        loop {
            self.skip_ws();
            if self.starts_with(b"<!--") {
                self.skip_comment()?;
            } else if self.starts_with(b"<?") {
                self.skip_pi()?;
            } else if self.starts_with(b"<!DOCTYPE") || self.starts_with(b"<!doctype") {
                self.skip_doctype()?;
            } else {
                break;
            }
        }
        Ok(())
    }

    fn skip_comment(&mut self) -> Result<(), String> {
        self.pos += 4;
        while self.pos + 2 < self.s.len() {
            if &self.s[self.pos..self.pos + 3] == b"-->" {
                self.pos += 3;
                return Ok(());
            }
            self.pos += 1;
        }
        Err("Unterminated XML comment.".to_string())
    }

    fn skip_pi(&mut self) -> Result<(), String> {
        self.pos += 2;
        while self.pos + 1 < self.s.len() {
            if &self.s[self.pos..self.pos + 2] == b"?>" {
                self.pos += 2;
                return Ok(());
            }
            self.pos += 1;
        }
        Err("Unterminated XML processing instruction.".to_string())
    }

    fn skip_doctype(&mut self) -> Result<(), String> {
        self.pos += 9;
        let mut depth = 1usize;
        let mut in_quote: Option<u8> = None;
        while self.pos < self.s.len() {
            let b = self.s[self.pos];
            self.pos += 1;
            if let Some(q) = in_quote {
                if b == q {
                    in_quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                in_quote = Some(b);
            } else if b == b'<' || b == b'[' {
                depth += 1;
            } else if b == b'>' || b == b']' {
                depth -= 1;
                if depth == 0 {
                    return Ok(());
                }
            }
        }
        Err("Unterminated XML DOCTYPE.".to_string())
    }

    fn read_name(&mut self) -> Result<String, String> {
        let start = self.pos;
        while self.pos < self.s.len() {
            let b = self.s[self.pos];
            if b.is_ascii_alphanumeric()
                || matches!(b, b'_' | b'-' | b':' | b'.')
                || b >= 0x80
            {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err("Expected XML name.".to_string());
        }
        let raw = std::str::from_utf8(&self.s[start..self.pos])
            .map_err(|_| "Invalid UTF-8 in XML name.".to_string())?;
        Ok(strip_ns(raw).to_owned())
    }

    fn read_attr_value(&mut self) -> Result<String, String> {
        if self.pos >= self.s.len() {
            return Err("Unexpected EOF in XML attribute.".to_string());
        }
        let quote = self.s[self.pos];
        if quote != b'"' && quote != b'\'' {
            return Err("Expected quote for XML attribute value.".to_string());
        }
        self.pos += 1;
        let start = self.pos;
        while self.pos < self.s.len() && self.s[self.pos] != quote {
            self.pos += 1;
        }
        if self.pos >= self.s.len() {
            return Err("Unterminated XML attribute value.".to_string());
        }
        let raw = std::str::from_utf8(&self.s[start..self.pos])
            .map_err(|_| "Invalid UTF-8 in XML attribute.".to_string())?;
        self.pos += 1;
        unescape_xml(raw)
    }

    fn parse_root(&mut self) -> Result<XmlNode, String> {
        self.skip_misc()?;
        if self.pos >= self.s.len() || self.s[self.pos] != b'<' {
            return Err("Missing XML root element.".to_string());
        }
        self.parse_element(0)
    }

    fn parse_element(&mut self, depth: usize) -> Result<XmlNode, String> {
        if depth > MAX_XML_DEPTH {
            return Err("XML nesting depth limit exceeded.".to_string());
        }
        if self.s.get(self.pos) != Some(&b'<') {
            return Err("Expected '<' starting XML element.".to_string());
        }
        self.pos += 1;
        let tag = self.read_name()?;
        let mut attrs = Vec::new();
        loop {
            self.skip_ws();
            if self.starts_with(b"/>") {
                self.pos += 2;
                return Ok(XmlNode {
                    tag,
                    attrs,
                    text: String::new(),
                    children: Vec::new(),
                });
            }
            if self.s.get(self.pos) == Some(&b'>') {
                self.pos += 1;
                break;
            }
            let attr_name = self.read_name()?;
            self.skip_ws();
            if self.s.get(self.pos) != Some(&b'=') {
                return Err(format!("Expected '=' after attribute '{attr_name}'."));
            }
            self.pos += 1;
            self.skip_ws();
            let val = self.read_attr_value()?;
            attrs.push((attr_name, val));
        }

        let mut text = String::new();
        let mut children = Vec::new();
        loop {
            if self.pos >= self.s.len() {
                return Err(format!("Unterminated XML element <{tag}>."));
            }
            if self.starts_with(b"</") {
                self.pos += 2;
                let close_tag = self.read_name()?;
                self.skip_ws();
                if self.s.get(self.pos) != Some(&b'>') {
                    return Err(format!("Expected '>' closing </{close_tag}>."));
                }
                self.pos += 1;
                if close_tag != tag {
                    return Err(format!("Mismatched XML closing tag: <{tag}> vs </{close_tag}>."));
                }
                break;
            } else if self.starts_with(b"<!--") {
                self.skip_comment()?;
            } else if self.starts_with(b"<![CDATA[") {
                self.pos += 9;
                let start = self.pos;
                while self.pos + 2 < self.s.len() && &self.s[self.pos..self.pos + 3] != b"]]>" {
                    self.pos += 1;
                }
                if self.pos + 2 >= self.s.len() {
                    return Err("Unterminated XML CDATA section.".to_string());
                }
                let cdata = std::str::from_utf8(&self.s[start..self.pos])
                    .map_err(|_| "Invalid UTF-8 in CDATA.".to_string())?;
                text.push_str(cdata);
                self.pos += 3;
            } else if self.starts_with(b"<?") {
                self.skip_pi()?;
            } else if self.s[self.pos] == b'<' {
                children.push(self.parse_element(depth + 1)?);
            } else {
                let start = self.pos;
                while self.pos < self.s.len() && self.s[self.pos] != b'<' {
                    self.pos += 1;
                }
                let raw = std::str::from_utf8(&self.s[start..self.pos])
                    .map_err(|_| "Invalid UTF-8 in XML text.".to_string())?;
                let decoded = unescape_xml(raw)?;
                text.push_str(&decoded);
            }
        }

        Ok(XmlNode {
            tag,
            attrs,
            text,
            children,
        })
    }
}

#[inline]
fn strip_ns(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

pub fn unescape_xml(raw: &str) -> Result<String, String> {
    if !raw.contains('&') {
        return Ok(raw.to_owned());
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let Some(semi) = after.find(';') else {
            out.push('&');
            rest = after;
            continue;
        };
        let ent = &after[..semi];
        match ent {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                if let Ok(cp) = u32::from_str_radix(&ent[2..], 16) {
                    if let Some(ch) = char::from_u32(cp) {
                        out.push(ch);
                    }
                }
            }
            _ if ent.starts_with('#') => {
                if let Ok(cp) = ent[1..].parse::<u32>() {
                    if let Some(ch) = char::from_u32(cp) {
                        out.push(ch);
                    }
                }
            }
            _ => {
                out.push('&');
                out.push_str(ent);
                out.push(';');
            }
        }
        rest = &after[semi + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn escape_text(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

fn escape_attr(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_entities_cdata_comments_pi_and_namespaces() {
        let xml = br#"<?xml version="1.0" encoding="utf-8"?>
<!-- header comment -->
<!DOCTYPE GDTF>
<gdtf:GDTF xmlns:gdtf="http://gdtf.org" DataVersion="1.2">
  <gdtf:FixtureType Name="Spot &amp; Beam &#x41;&#66;">
    <Note><![CDATA[<raw & unescaped>]]></Note>
  </gdtf:FixtureType>
</gdtf:GDTF>"#;
        let root = parse_bytes(xml).unwrap();
        assert_eq!(root.tag, "GDTF");
        assert_eq!(root.attr("DataVersion"), Some("1.2"));
        let ft = root.find("FixtureType").unwrap();
        assert_eq!(ft.attr("Name"), Some("Spot & Beam AB"));
        assert_eq!(ft.child_text("Note"), Some("<raw & unescaped>"));
    }

    #[test]
    fn utf8_bom_and_cp1252_fallback() {
        let bom_xml = b"\xEF\xBB\xBF<Root a=\"1\"/>";
        assert_eq!(parse_bytes(bom_xml).unwrap().tag, "Root");

        let cp1252_xml = b"<Root Name=\"Caf\xE9 \x80\"/>";
        let node = parse_bytes(cp1252_xml).unwrap();
        assert_eq!(node.attr("Name"), Some("Café €"));
    }

    #[test]
    fn writer_roundtrip() {
        let mut root = XmlNode::new("MA").with_attr("major_vers", "3");
        let child = XmlNode::new("Fixture")
            .with_attr("name", "Spot \"1\" & <2>")
            .with_attr("fix_id", "101");
        root.children.push(child);
        let written = root.to_xml_document();
        let reparsed = parse_str(&written).unwrap();
        assert_eq!(reparsed.tag, "MA");
        assert_eq!(
            reparsed.child("Fixture").unwrap().attr("name"),
            Some("Spot \"1\" & <2>")
        );
    }
}
