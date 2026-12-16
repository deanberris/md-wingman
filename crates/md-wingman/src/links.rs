//! Links between Markdown files: the headings a link can name, the links a
//! document makes, where a link leads, and what is being typed when a link
//! is half written.
//!
//! Links stay plain Markdown, `[text](other.md#section)`, so a folder of
//! posts reads the same in any other tool. A section is named the way
//! GitHub and most site generators name it: the heading in lower case,
//! punctuation dropped, spaces as hyphens.
//!
//! Everything here is plain functions over text and paths, tested without a
//! window or a disk.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

use markdown::mdast::Node;
use markdown::{Constructs, ParseOptions, to_mdast};

/// A heading, as a place a link can go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub title: String,
    pub depth: u8,
    /// What a link says after `#` to mean this heading.
    pub slug: String,
    /// Where the heading is in the document.
    pub range: Range<usize>,
}

/// A link a document makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// Where it leads, as written.
    pub dest: String,
    /// The whole link in the document, label and all.
    pub range: Range<usize>,
}

/// What a document says about itself and where it points.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    /// The front matter's `title`, or the first top-level heading.
    pub title: Option<String>,
    pub headings: Vec<Heading>,
    pub links: Vec<Link>,
}

fn parse_options() -> ParseOptions {
    ParseOptions {
        constructs: Constructs {
            frontmatter: true,
            ..Constructs::gfm()
        },
        ..ParseOptions::gfm()
    }
}

/// Reads a document's title, headings and links.
pub fn parse(text: &str) -> Parsed {
    let Ok(root) = to_mdast(text, &parse_options()) else {
        return Parsed::default();
    };
    let mut parsed = Parsed::default();
    let mut front_matter_title = None;
    let mut used = HashMap::new();
    walk(&root, &mut |node| match node {
        Node::Yaml(yaml) => front_matter_title = title_in(&yaml.value, ':'),
        Node::Toml(toml) => front_matter_title = title_in(&toml.value, '='),
        Node::Heading(heading) => {
            let Some(position) = &heading.position else {
                return;
            };
            let title = crate::outline::plain_text(node);
            parsed.headings.push(Heading {
                slug: unique(slug(&title), &mut used),
                title,
                depth: heading.depth,
                range: position.start.offset..position.end.offset,
            });
        }
        Node::Link(link) => parsed.links.extend(link_of(&link.url, node)),
        Node::Definition(definition) => parsed.links.extend(link_of(&definition.url, node)),
        _ => {}
    });
    let first_heading = || {
        let top = parsed.headings.iter().find(|h| h.depth == 1);
        top.map(|h| h.title.clone()).filter(|t| !t.is_empty())
    };
    parsed.title = front_matter_title.or_else(first_heading);
    parsed
}

fn link_of(url: &str, node: &Node) -> Option<Link> {
    let position = node.position()?;
    Some(Link {
        dest: url.to_string(),
        range: position.start.offset..position.end.offset,
    })
}

fn walk(node: &Node, visit: &mut impl FnMut(&Node)) {
    visit(node);
    for child in node.children().into_iter().flatten() {
        walk(child, visit);
    }
}

/// The `title` a block of front matter gives, with `separator` between a
/// key and its value.
fn title_in(front_matter: &str, separator: char) -> Option<String> {
    let line = front_matter.lines().find_map(|line| {
        let (key, value) = line.split_once(separator)?;
        (key.trim() == "title").then_some(value)
    })?;
    let title = line.trim().trim_matches(['"', '\'']).trim();
    (!title.is_empty()).then(|| title.to_string())
}

/// What a link says after `#` for a heading that reads `title`.
pub fn slug(title: &str) -> String {
    let kept = title.trim().chars().filter_map(|c| match c {
        ' ' => Some('-'),
        '-' | '_' => Some(c),
        c if c.is_alphanumeric() => Some(c),
        _ => None,
    });
    kept.flat_map(char::to_lowercase).collect()
}

/// A second heading with the same words gets `-1` after its slug, a third
/// `-2`, as GitHub does it.
fn unique(slug: String, used: &mut HashMap<String, usize>) -> String {
    let seen = used.entry(slug.clone()).or_insert(0);
    *seen += 1;
    match *seen {
        1 => slug,
        n => format!("{slug}-{}", n - 1),
    }
}

/// Where a link leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dest {
    /// Somewhere on the web, or anything else with a scheme.
    Web,
    /// A heading of the same document.
    Section(String),
    /// Another file, as the link writes its path, and maybe a heading in it.
    File {
        path: String,
        section: Option<String>,
    },
}

/// Tells a link to a file from one to the web or to a section.
pub fn dest(link: &str) -> Dest {
    let link = link.trim();
    if has_scheme(link) || link.starts_with("//") {
        return Dest::Web;
    }
    let (path, section) = match link.split_once('#') {
        Some((path, section)) => (path, Some(decode(section).to_lowercase())),
        None => (link, None),
    };
    // A query means nothing for a file on disk.
    let path = path.split('?').next().unwrap_or_default();
    match (path.is_empty(), section) {
        (true, section) => Dest::Section(section.unwrap_or_default()),
        (false, section) => Dest::File {
            path: decode(path),
            section: section.filter(|s| !s.is_empty()),
        },
    }
}

fn has_scheme(link: &str) -> bool {
    let Some((scheme, _)) = link.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

/// The file a link's path means: from the folder of the document it is in,
/// or from the project's folder when it starts with `/`, as on a website.
/// `.` and `..` are worked out without looking at the disk.
pub fn resolve(root: Option<&Path>, from_dir: &Path, path: &str) -> PathBuf {
    let joined = match (path.strip_prefix('/'), root) {
        (Some(rest), Some(root)) => root.join(rest),
        _ => from_dir.join(path),
    };
    normalize(&joined)
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// The path a link in a document in `from_dir` writes to reach `to`. Both
/// are paths from the same place.
pub fn relative(from_dir: &Path, to: &Path) -> String {
    let (from_dir, to) = (normalize(from_dir), normalize(to));
    let from: Vec<_> = from_dir.components().collect();
    let to: Vec<_> = to.components().collect();
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let up = std::iter::repeat_n("..".to_string(), from.len() - shared);
    let down = to[shared..]
        .iter()
        .map(|part| encode(&part.as_os_str().to_string_lossy()));
    up.chain(down).collect::<Vec<_>>().join("/")
}

/// Escapes what would end or confuse a link's destination.
fn encode(part: &str) -> String {
    let mut out = String::with_capacity(part.len());
    for c in part.chars() {
        match c {
            ' ' | '(' | ')' | '<' | '>' | '#' | '?' | '%' | '"' => {
                out.push_str(&format!("%{:02X}", c as u32))
            }
            c => out.push(c),
        }
    }
    out
}

/// Reads `%20` and the like back into the characters they stand for.
pub fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let escaped = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The link `offset` is in or at the edge of.
pub fn link_at(text: &str, offset: usize) -> Option<Link> {
    let links = parse(text).links;
    links
        .into_iter()
        .find(|link| link.range.start <= offset && offset <= link.range.end)
}

/// A link being written, as far as the cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typing {
    /// Where a link leads: `[label](so far`.
    Dest {
        /// The label between the brackets.
        label: Range<usize>,
        /// What stands for the destination: from after `(` to the `)` that
        /// closes it, or to the cursor when nothing does yet.
        dest: Range<usize>,
        /// What of it is before the cursor.
        typed: String,
        /// A `)` already follows.
        closed: bool,
    },
    /// A name to look up, after `[[`. What is chosen replaces `range`,
    /// brackets and all, with a plain link.
    Lookup { range: Range<usize>, typed: String },
}

/// What link, if any, is being written on the cursor's line just before
/// the cursor.
pub fn typing(text: &str, cursor: usize) -> Option<Typing> {
    let before = text.get(..cursor)?;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let line = &before[line_start..];
    let after = &text[cursor..];
    let dest = line.rfind("](").map(|at| line_start + at);
    let lookup = line.rfind("[[").map(|at| line_start + at);
    match (dest, lookup) {
        (Some(dest), Some(lookup)) if lookup > dest => typing_lookup(text, lookup, cursor, after),
        (Some(dest), _) => typing_dest(text, line_start, dest, cursor, after),
        (None, Some(lookup)) => typing_lookup(text, lookup, cursor, after),
        (None, None) => None,
    }
}

fn typing_dest(
    text: &str,
    line_start: usize,
    bracket: usize,
    cursor: usize,
    after: &str,
) -> Option<Typing> {
    let start = bracket + 2;
    let typed = &text[start..cursor];
    if typed.contains(|c: char| c == ')' || c.is_whitespace()) {
        return None;
    }
    let open = text[line_start..bracket].rfind('[')?;
    // An image names a picture, not a place to go.
    if text[line_start..line_start + open].ends_with('!') {
        return None;
    }
    let rest = after
        .find(|c: char| c == ')' || c.is_whitespace())
        .unwrap_or(after.len());
    let closed = after[rest..].starts_with(')');
    let end = if closed { cursor + rest } else { cursor };
    Some(Typing::Dest {
        label: line_start + open + 1..bracket,
        dest: start..end,
        typed: typed.to_string(),
        closed,
    })
}

fn typing_lookup(text: &str, open: usize, cursor: usize, after: &str) -> Option<Typing> {
    let typed = &text[open + 2..cursor];
    if typed.contains([']', '[']) {
        return None;
    }
    // Brackets the editor closed by itself go with the rest.
    let closing = after.chars().take(2).take_while(|c| *c == ']').count();
    Some(Typing::Lookup {
        range: open..cursor + closing,
        typed: typed.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Dest, Typing, dest, link_at, parse, relative, resolve, slug, typing};

    const POST: &str = "\
---
title: \"Three towers\"
date: 2026-12-01
---

# The towers

See [the first post](first.md#how-it-began) and [the site](https://example.com).

## Why now?

More in [notes](../notes/a%20b.md), or [above](#the-towers). ![A tower](tower.png)

## Why now?

[ref]: drafts/later.md
";

    #[test]
    fn a_document_gives_its_title_headings_and_links() {
        let parsed = parse(POST);
        assert_eq!(parsed.title.as_deref(), Some("Three towers"));
        let headings: Vec<_> = parsed
            .headings
            .iter()
            .map(|h| (h.depth, h.title.as_str(), h.slug.as_str()))
            .collect();
        assert_eq!(
            headings,
            [
                (1, "The towers", "the-towers"),
                (2, "Why now?", "why-now"),
                (2, "Why now?", "why-now-1"),
            ]
        );
        assert_eq!(&POST[parsed.headings[0].range.clone()], "# The towers");
        let links: Vec<_> = parsed.links.iter().map(|l| l.dest.as_str()).collect();
        assert_eq!(
            links,
            [
                "first.md#how-it-began",
                "https://example.com",
                "../notes/a%20b.md",
                "#the-towers",
                "drafts/later.md",
            ]
        );
        assert_eq!(
            &POST[parsed.links[0].range.clone()],
            "[the first post](first.md#how-it-began)"
        );
    }

    #[test]
    fn the_title_falls_back_to_the_first_heading() {
        assert_eq!(
            parse("# Hello *there*\n").title.as_deref(),
            Some("Hello there")
        );
        assert_eq!(
            parse("+++\ntitle = 'Toml'\n+++\n# H\n").title.as_deref(),
            Some("Toml")
        );
        assert_eq!(parse("Just words.\n").title, None);
        // Front matter isn't mistaken for a heading.
        assert!(parse("---\ndate: 2026\n---\nWords.\n").headings.is_empty());
    }

    #[test]
    fn slugs_read_as_github_writes_them() {
        assert_eq!(slug("Why now?"), "why-now");
        assert_eq!(
            slug("  Rust & gpui: a 2-part look "),
            "rust--gpui-a-2-part-look"
        );
        assert_eq!(slug("Über_uns"), "über_uns");
    }

    #[test]
    fn a_link_leads_to_the_web_a_section_or_a_file() {
        assert_eq!(dest("https://example.com/a.md"), Dest::Web);
        assert_eq!(dest("mailto:a@example.com"), Dest::Web);
        assert_eq!(dest("#Why-Now"), Dest::Section("why-now".into()));
        assert_eq!(
            dest("../notes/a%20b.md#part-2"),
            Dest::File {
                path: "../notes/a b.md".into(),
                section: Some("part-2".into())
            }
        );
        assert_eq!(
            dest("first.md"),
            Dest::File {
                path: "first.md".into(),
                section: None
            }
        );
    }

    #[test]
    fn a_path_resolves_from_the_document_or_the_project() {
        let root = Path::new("/blog");
        let dir = Path::new("/blog/posts/2026");
        assert_eq!(
            resolve(Some(root), dir, "../first.md"),
            PathBuf::from("/blog/posts/first.md")
        );
        assert_eq!(
            resolve(Some(root), dir, "./a/b.md"),
            PathBuf::from("/blog/posts/2026/a/b.md")
        );
        assert_eq!(
            resolve(Some(root), dir, "/about.md"),
            PathBuf::from("/blog/about.md")
        );
    }

    #[test]
    fn a_link_is_written_from_where_the_document_is() {
        let link = |from: &str, to: &str| relative(Path::new(from), Path::new(to));
        assert_eq!(link("", "first.md"), "first.md");
        assert_eq!(link("posts", "posts/first.md"), "first.md");
        assert_eq!(link("posts/2026", "notes/a b.md"), "../../notes/a%20b.md");
        assert_eq!(link("posts", "posts/2026/x (1).md"), "2026/x%20%281%29.md");
    }

    #[test]
    fn the_link_under_the_cursor_is_found() {
        let at = POST.find("first.md").unwrap();
        assert_eq!(link_at(POST, at).unwrap().dest, "first.md#how-it-began");
        let label = POST.find("the first post").unwrap();
        assert_eq!(link_at(POST, label).unwrap().dest, "first.md#how-it-began");
        assert_eq!(link_at(POST, POST.find("More in").unwrap()), None);
    }

    /// `text` with `|` where the cursor is.
    fn typed(text: &str) -> Option<Typing> {
        let cursor = text.find('|').unwrap();
        typing(&text.replace('|', ""), cursor)
    }

    #[test]
    fn a_destination_being_typed_is_seen() {
        assert_eq!(
            typed("See [the post](fir|"),
            Some(Typing::Dest {
                label: 5..13,
                dest: 15..18,
                typed: "fir".into(),
                closed: false
            })
        );
        // The closing bracket is already there: all of what's between is
        // replaced.
        assert_eq!(
            typed("See [the post](fir|st.md) today"),
            Some(Typing::Dest {
                label: 5..13,
                dest: 15..23,
                typed: "fir".into(),
                closed: true
            })
        );
        assert_eq!(
            typed("[](|)"),
            Some(Typing::Dest {
                label: 1..1,
                dest: 3..3,
                typed: String::new(),
                closed: true
            })
        );
    }

    #[test]
    fn text_after_a_link_is_not_a_destination() {
        assert_eq!(typed("See [a](b.md) and|"), None);
        assert_eq!(typed("See [a](b.md and|"), None);
        assert_eq!(typed("![A tower](tow|"), None);
        assert_eq!(typed("Plain words|"), None);
        assert_eq!(typed("[a](b.md)\nnext line|"), None);
    }

    #[test]
    fn a_name_being_looked_up_is_seen() {
        assert_eq!(
            typed("See [[first po|"),
            Some(Typing::Lookup {
                range: 4..14,
                typed: "first po".into()
            })
        );
        // Brackets the editor closed are replaced too.
        assert_eq!(
            typed("See [[fir|]] now"),
            Some(Typing::Lookup {
                range: 4..11,
                typed: "fir".into()
            })
        );
        assert_eq!(typed("See [[done]] and|"), None);
        // The later of the two is the one being written.
        assert!(matches!(
            typed("[a](b.md) [[x|"),
            Some(Typing::Lookup { .. })
        ));
        assert!(matches!(typed("[[x]] [a](b|"), Some(Typing::Dest { .. })));
    }
}
