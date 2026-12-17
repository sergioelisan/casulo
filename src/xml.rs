//! Small helpers for reading and splicing libvirt XML. Reading goes through
//! roxmltree; edits replace exact byte ranges, so the rest of the document
//! (comments, formatting, unknown elements) is kept as libvirt wrote it.

use std::ops::Range;

pub use roxmltree::{Document, Node};

pub fn parse(xml: &str) -> Result<Document<'_>, String> {
    Document::parse(xml).map_err(|e| format!("XML inválido: {e}"))
}

/// First child element of `node` called `name`.
pub fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|c| c.has_tag_name(name))
}

/// Every child element of `node` called `name`.
pub fn children<'a, 'i>(node: Node<'a, 'i>, name: &str) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(move |c| c.has_tag_name(name))
}

/// Attribute `attr` of the first child `name` of `node`.
pub fn child_attr<'a>(node: Node<'a, '_>, name: &str, attr: &str) -> Option<&'a str> {
    child(node, name)?.attribute(attr)
}

/// Text of an element, trimmed.
pub fn text<'a>(node: Node<'a, '_>) -> &'a str {
    node.text().unwrap_or("").trim()
}

pub fn replace(xml: &str, range: Range<usize>, with: &str) -> String {
    let mut out = String::with_capacity(xml.len() + with.len());
    out.push_str(&xml[..range.start]);
    out.push_str(with);
    out.push_str(&xml[range.end..]);
    out
}

/// Removes an element together with the indentation and newline before it.
pub fn remove(xml: &str, range: Range<usize>) -> String {
    let before = &xml[..range.start];
    let trimmed = before.trim_end_matches([' ', '\t']);
    let start = if trimmed.ends_with('\n') { trimmed.len() - 1 } else { range.start };
    replace(xml, start..range.end, "")
}

/// Inserts `what` as the last child of `node` (which must have an end tag).
pub fn append_child(xml: &str, node: Node, what: &str) -> Result<String, String> {
    let r = node.range();
    let close = format!("</{}>", node.tag_name().name());
    let elem = &xml[r.clone()];
    if elem.ends_with(&close) {
        let at = r.end - close.len();
        // Indent one level deeper than the parent's closing tag.
        let line = &xml[..at];
        let indent: String = line.rsplit('\n').next().unwrap_or("").chars().take_while(|c| *c == ' ').collect();
        Ok(replace(xml, at..at, &format!("  {what}\n{indent}")))
    } else if elem.ends_with("/>") {
        // <devices/>: open it up.
        let name = node.tag_name().name();
        let open = &elem[..elem.len() - 2];
        Ok(replace(xml, r, &format!("{open}>{what}</{name}>")))
    } else {
        Err(format!("não foi possível editar <{}>", node.tag_name().name()))
    }
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\'', "&apos;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_child() {
        let xml = "<domain>\n  <devices>\n    <disk/>\n  </devices>\n</domain>";
        let doc = parse(xml).unwrap();
        let dev = child(doc.root_element(), "devices").unwrap();
        let out = append_child(xml, dev, "<input type='tablet'/>").unwrap();
        assert_eq!(out, "<domain>\n  <devices>\n    <disk/>\n    <input type='tablet'/>\n  </devices>\n</domain>");

    }

    #[test]
    fn opens_self_closing() {
        let xml = "<domain><devices/></domain>";
        let doc = parse(xml).unwrap();
        let dev = child(doc.root_element(), "devices").unwrap();
        assert_eq!(append_child(xml, dev, "<x/>").unwrap(), "<domain><devices><x/></devices></domain>");
    }
}
