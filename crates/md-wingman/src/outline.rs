//! The document's outline: every block in it, not only the headings, so the
//! preview's navigation pane can reach any paragraph, list, quote, code
//! block, table or footnote.

use std::ops::Range;

use markdown::mdast::Node;
use markdown::{ParseOptions, to_mdast};

/// How much of a block's text its entry shows.
const LABEL_CHARS: usize = 48;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A heading and its depth, 1 to 6.
    Heading(u8),
    Paragraph,
    List,
    Quote,
    Code,
    Table,
    /// A footnote and its label.
    Footnote(String),
}

impl Kind {
    /// A mark to tell the kinds apart at a glance.
    pub fn glyph(&self) -> &'static str {
        match self {
            Kind::Heading(_) => "#",
            Kind::Paragraph => "¶",
            Kind::List => "•",
            Kind::Quote => "“",
            Kind::Code => "{}",
            Kind::Table => "▤",
            Kind::Footnote(_) => "†",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub kind: Kind,
    /// The start of the block's text, or what it is when it has none.
    pub label: String,
    /// Where the block is in the text the outline was made from.
    pub range: Range<usize>,
    /// How far in to draw it: a heading by its depth, anything else one
    /// further in than the heading it comes under.
    pub level: u8,
}

/// The blocks of `text`, in order. Rules, link definitions and raw HTML
/// aren't places to go, so they're left out.
pub fn outline(text: &str) -> Vec<Entry> {
    let Ok(Node::Root(root)) = to_mdast(text, &ParseOptions::gfm()) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    let mut under = 0;
    for node in &root.children {
        let Some(kind) = kind_of(node) else {
            continue;
        };
        let Some(position) = node.position() else {
            continue;
        };
        let level = match kind {
            Kind::Heading(depth) => {
                under = depth;
                depth - 1
            }
            _ => under,
        };
        // A list's position runs on over the line break after it.
        let start = position.start.offset;
        let end = start + text[start..position.end.offset].trim_end().len();
        entries.push(Entry {
            label: label_of(node, &kind),
            kind,
            range: start..end,
            level,
        });
    }
    entries
}

fn kind_of(node: &Node) -> Option<Kind> {
    Some(match node {
        Node::Heading(heading) => Kind::Heading(heading.depth),
        Node::Paragraph(_) => Kind::Paragraph,
        Node::List(_) => Kind::List,
        Node::Blockquote(_) => Kind::Quote,
        Node::Code(_) | Node::Math(_) => Kind::Code,
        Node::Table(_) => Kind::Table,
        Node::FootnoteDefinition(def) => Kind::Footnote(def.identifier.to_lowercase()),
        _ => return None,
    })
}

fn label_of(node: &Node, kind: &Kind) -> String {
    let text = match node {
        Node::Code(code) => code.lang.clone().unwrap_or_default(),
        Node::List(list) => list.children.first().map(plain_text).unwrap_or_default(),
        Node::Table(table) => table.children.first().map(row_text).unwrap_or_default(),
        other => plain_text(other),
    };
    let text = shorten(&text);
    if !text.is_empty() {
        return text;
    }
    match kind {
        Kind::Heading(_) => "Heading",
        Kind::Paragraph => "Paragraph",
        Kind::List => "List",
        Kind::Quote => "Quote",
        Kind::Code => "Code",
        Kind::Table => "Table",
        Kind::Footnote(_) => "Footnote",
    }
    .to_string()
}

/// A node's text without its markup, with a space between its parts.
pub(crate) fn plain_text(node: &Node) -> String {
    match node {
        Node::Text(text) => text.value.clone(),
        Node::InlineCode(code) => code.value.clone(),
        Node::InlineMath(math) => math.value.clone(),
        Node::Image(image) => image.alt.clone(),
        // The marker says where the footnote is cited, not what's said.
        Node::FootnoteReference(_) => String::new(),
        Node::Break(_) => " ".into(),
        other => {
            let inline = matches!(
                other,
                Node::Paragraph(_)
                    | Node::Heading(_)
                    | Node::Emphasis(_)
                    | Node::Strong(_)
                    | Node::Delete(_)
                    | Node::Link(_)
                    | Node::LinkReference(_)
            );
            let parts: Vec<String> = other
                .children()
                .into_iter()
                .flatten()
                .map(plain_text)
                .filter(|part| !part.is_empty())
                .collect();
            parts.join(if inline { "" } else { " " })
        }
    }
}

/// A table row's cells, as its heading reads.
fn row_text(row: &Node) -> String {
    let cells: Vec<String> = row
        .children()
        .into_iter()
        .flatten()
        .map(plain_text)
        .collect();
    cells.join(" · ")
}

/// The first words of `text`, on one line.
fn shorten(text: &str) -> String {
    let mut short = String::new();
    for word in text.split_whitespace() {
        if !short.is_empty() && short.chars().count() + 1 + word.chars().count() > LABEL_CHARS {
            short.push('…');
            return short;
        }
        if !short.is_empty() {
            short.push(' ');
        }
        short.push_str(word);
    }
    if short.chars().count() > LABEL_CHARS {
        short = short.chars().take(LABEL_CHARS).collect();
        short.push('…');
    }
    short
}

#[cfg(test)]
mod tests {
    use super::{Kind, outline};

    const TEXT: &str = "\
Before any heading.

# The *three* towers

They are **very** tall, and there is a great deal more to say about them than fits.[^1]

- First item
- Second item

## Details

> Quoted words here.

```rust
fn main() {}
```

| Name | Height |
|------|--------|
| A    | 10     |

---

[^1]: A footnote.
";

    #[test]
    fn every_block_is_in_the_outline() {
        let entries = outline(TEXT);
        let shown: Vec<_> = entries
            .iter()
            .map(|e| (e.kind.clone(), e.label.as_str(), e.level))
            .collect();
        assert_eq!(
            shown,
            [
                (Kind::Paragraph, "Before any heading.", 0),
                (Kind::Heading(1), "The three towers", 0),
                (
                    Kind::Paragraph,
                    "They are very tall, and there is a great deal…",
                    1
                ),
                (Kind::List, "First item", 1),
                (Kind::Heading(2), "Details", 1),
                (Kind::Quote, "Quoted words here.", 2),
                (Kind::Code, "rust", 2),
                (Kind::Table, "Name · Height", 2),
                (Kind::Footnote("1".into()), "A footnote.", 2),
            ]
        );
    }

    #[test]
    fn an_entry_knows_where_its_block_is() {
        let entries = outline(TEXT);
        let list = entries.iter().find(|e| e.kind == Kind::List).unwrap();
        assert_eq!(&TEXT[list.range.clone()], "- First item\n- Second item");
        let heading = &entries[1];
        assert_eq!(&TEXT[heading.range.clone()], "# The *three* towers");
    }

    #[test]
    fn a_block_without_text_says_what_it_is() {
        let entries = outline("```\nlet x = 1;\n```\n\n![](a.png)\n");
        assert_eq!(entries[0].label, "Code");
        assert_eq!(entries[1].label, "Paragraph");
    }

    #[test]
    fn an_empty_document_has_no_outline() {
        assert!(outline("").is_empty());
        assert!(outline("\n\n").is_empty());
    }
}
