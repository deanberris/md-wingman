//! A project: a folder of Markdown files, read as a whole so the files can
//! be listed, linked to one another, and checked for links that lead
//! nowhere.
//!
//! Nothing is written to the folder. What is known of it is read from the
//! files themselves, in the background, and read again when they change.

use std::collections::HashMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::links::{self, Dest, Heading, Link, Typing};

/// The most files a project lists. A folder with more is cut off, with a
/// note, rather than read for minutes.
const MAX_FILES: usize = 5000;
/// Files larger than this are listed but not read for headings and links.
const MAX_BYTES: u64 = 2 * 1024 * 1024;
/// How deep below the project's folder files are looked for.
const MAX_DEPTH: usize = 12;
/// How many suggestions a menu offers.
const MAX_SUGGESTIONS: usize = 30;

/// One Markdown file of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    /// Its path from the project's folder.
    pub rel: PathBuf,
    pub title: Option<String>,
    pub headings: Vec<Heading>,
    pub links: Vec<Link>,
    /// When it was changed and how long it is, to read it again only when
    /// either differs.
    stamp: Option<(SystemTime, u64)>,
}

impl FileEntry {
    /// The file as given, read from `text`.
    pub fn read(rel: impl Into<PathBuf>, text: &str) -> Self {
        let parsed = links::parse(text);
        FileEntry {
            rel: rel.into(),
            title: parsed.title,
            headings: parsed.headings,
            links: parsed.links,
            stamp: None,
        }
    }

    /// The file's name without its folder.
    pub fn file_name(&self) -> String {
        let name = self.rel.file_name().unwrap_or(self.rel.as_os_str());
        name.to_string_lossy().into_owned()
    }

    /// What to call the file in a link: its title, or its name without
    /// `.md`.
    pub fn name(&self) -> String {
        if let Some(title) = &self.title {
            return title.clone();
        }
        let stem = self.rel.file_stem().unwrap_or(self.rel.as_os_str());
        stem.to_string_lossy().into_owned()
    }

    /// The path as a link from the project's folder would write it, for
    /// showing and for matching what is typed.
    pub fn shown_path(&self) -> String {
        let parts = self.rel.components();
        parts
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    }

    fn dir(&self) -> &Path {
        self.rel.parent().unwrap_or(Path::new(""))
    }
}

/// What is known of a project's files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Index {
    /// In the order the pane lists them.
    pub files: Vec<FileEntry>,
    /// There were more files than are listed.
    pub truncated: bool,
}

impl Index {
    pub fn file(&self, rel: &Path) -> Option<&FileEntry> {
        self.files.iter().find(|file| file.rel == rel)
    }

    /// The files that link to `target`, each with its first link there.
    pub fn backlinks(&self, target: &Path) -> Vec<(&FileEntry, &Link)> {
        let linking = self.files.iter().filter(|file| file.rel != target);
        linking
            .filter_map(|file| {
                let link = file.links.iter().find(|link| {
                    matches!(links::dest(&link.dest), Dest::File { path, .. }
                        if resolve_in_project(file.dir(), &path) == target)
                })?;
                Some((file, link))
            })
            .collect()
    }
}

/// Where a link's path leads, from the project's folder.
fn resolve_in_project(from_dir: &Path, path: &str) -> PathBuf {
    links::resolve(Some(Path::new("")), from_dir, path)
}

pub fn is_markdown(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str());
    extension.is_some_and(|e| {
        ["md", "markdown", "mdx"]
            .iter()
            .any(|known| e.eq_ignore_ascii_case(known))
    })
}

/// Reads the Markdown files under `root`. A file that hasn't changed since
/// `previous` was read is taken from there.
pub fn scan(root: &Path, previous: &Index) -> Index {
    let known: HashMap<&Path, &FileEntry> = previous
        .files
        .iter()
        .map(|file| (file.rel.as_path(), file))
        .collect();
    let mut found = Vec::new();
    let mut truncated = false;
    collect(root, Path::new(""), 0, &mut found, &mut truncated);
    found.sort_by_cached_key(|rel| sort_key(rel));
    let files = found
        .into_iter()
        .map(|rel| read_file(root, rel, &known))
        .collect();
    Index { files, truncated }
}

/// Folders first within a folder, then names without regard to case.
fn sort_key(rel: &Path) -> Vec<(bool, String)> {
    let parts: Vec<_> = rel.components().collect();
    let last = parts.len().saturating_sub(1);
    let key = |(at, part): (usize, &std::path::Component)| {
        let name = part.as_os_str().to_string_lossy().to_lowercase();
        (at == last, name)
    };
    parts.iter().enumerate().map(key).collect()
}

fn collect(root: &Path, dir: &Path, depth: usize, found: &mut Vec<PathBuf>, truncated: &mut bool) {
    let Ok(entries) = fs::read_dir(root.join(dir)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let rel = dir.join(&name);
        if kind.is_dir() && depth < MAX_DEPTH && !skipped(&name.to_string_lossy()) {
            collect(root, &rel, depth + 1, found, truncated);
            continue;
        }
        if !kind.is_file() || !is_markdown(&rel) {
            continue;
        }
        if found.len() >= MAX_FILES {
            *truncated = true;
            return;
        }
        found.push(rel);
    }
}

/// Folders that hold no writing: hidden ones, and what build tools fill.
fn skipped(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "node_modules" | "target")
}

fn read_file(root: &Path, rel: PathBuf, known: &HashMap<&Path, &FileEntry>) -> FileEntry {
    let path = root.join(&rel);
    let stamp = fs::metadata(&path)
        .ok()
        .and_then(|meta| Some((meta.modified().ok()?, meta.len())));
    if let Some(before) = known.get(rel.as_path())
        && stamp.is_some()
        && before.stamp == stamp
    {
        return (*before).clone();
    }
    let small = stamp.is_none_or(|(_, len)| len <= MAX_BYTES);
    let text = small.then(|| fs::read_to_string(&path).ok()).flatten();
    FileEntry {
        stamp,
        ..FileEntry::read(rel, text.as_deref().unwrap_or_default())
    }
}

/// A line of the files pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Folder {
        name: String,
        depth: usize,
    },
    /// The file at `index` in the index.
    File {
        index: usize,
        depth: usize,
    },
}

/// The pane's lines: each folder once, above what is in it. With a filter,
/// only the files whose path or title has every word of it.
pub fn rows(index: &Index, filter: &str) -> Vec<Row> {
    let words = words_of(filter);
    let mut rows = Vec::new();
    let mut open: Vec<String> = Vec::new();
    for (at, file) in index.files.iter().enumerate() {
        if !matches(file, None, &words) {
            continue;
        }
        let folders: Vec<String> = file
            .dir()
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect();
        let shared = open
            .iter()
            .zip(&folders)
            .take_while(|(a, b)| a == b)
            .count();
        for (depth, name) in folders.iter().enumerate().skip(shared) {
            rows.push(Row::Folder {
                name: name.clone(),
                depth,
            });
        }
        rows.push(Row::File {
            index: at,
            depth: folders.len(),
        });
        open = folders;
    }
    rows
}

fn words_of(typed: &str) -> Vec<String> {
    typed.split_whitespace().map(str::to_lowercase).collect()
}

/// Whether every word is in the file's path or title, or in `heading`.
fn matches(file: &FileEntry, heading: Option<&Heading>, words: &[String]) -> bool {
    let path = file.shown_path().to_lowercase();
    let title = file.title.as_deref().unwrap_or_default().to_lowercase();
    let heading = heading.map(|h| h.title.to_lowercase()).unwrap_or_default();
    words
        .iter()
        .all(|word| path.contains(word) || title.contains(word) || heading.contains(word))
}

/// A link of the open document that leads nowhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Broken {
    pub link: Link,
    pub why: String,
}

/// The links among `links` that name a file the project doesn't have, or a
/// section the file doesn't have. `doc` is the document's own path in the
/// project, when it is in it, and `headings` its own headings as they are
/// now. Links to the web, and to files that aren't Markdown, aren't
/// checked.
pub fn broken_links(
    index: &Index,
    doc: Option<&Path>,
    headings: &[Heading],
    links: &[Link],
) -> Vec<Broken> {
    let check = |link: &Link| {
        let why = match links::dest(&link.dest) {
            Dest::Web => return None,
            Dest::Section(section) => missing_section(headings, &section)?,
            Dest::File { path, section } => {
                let dir = doc?.parent().unwrap_or(Path::new(""));
                let target = resolve_in_project(dir, &path);
                if !is_markdown(&target) || target.starts_with("..") {
                    return None;
                }
                match (index.file(&target), section) {
                    (None, _) => format!("No file {}", target.display()),
                    (Some(_), None) => return None,
                    (Some(file), Some(section)) if Some(file.rel.as_path()) == doc => {
                        missing_section(headings, &section)?
                    }
                    (Some(file), Some(section)) => missing_section(&file.headings, &section)?,
                }
            }
        };
        Some(Broken {
            link: link.clone(),
            why,
        })
    };
    links.iter().filter_map(check).collect()
}

fn missing_section(headings: &[Heading], section: &str) -> Option<String> {
    let found = section.is_empty() || headings.iter().any(|h| h.slug == section);
    (!found).then(|| format!("No section #{section}"))
}

/// Something to put in place of what is being typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// What the menu shows.
    pub label: String,
    /// Smaller, beside it: where it is.
    pub detail: String,
    /// What it replaces in the document, and with what.
    pub range: Range<usize>,
    pub text: String,
    /// A section rather than a whole file.
    pub section: bool,
}

/// What to offer for the link being written. `doc` is the open document's
/// path in the project, when it is in it, and `headings` its own headings
/// as they are now, which the copy on disk may not have yet.
pub fn suggestions(
    index: &Index,
    doc: Option<&Path>,
    headings: &[Heading],
    typing: &Typing,
) -> Vec<Suggestion> {
    let dir = doc.and_then(Path::parent).unwrap_or(Path::new(""));
    let mut found = match typing {
        Typing::Dest { typed, .. } if links::dest(typed) == Dest::Web => Vec::new(),
        Typing::Dest { dest, typed, .. } if typed.contains('#') => {
            sections_of_named_file(index, doc, headings, dir, dest, typed)
        }
        _ => {
            let typed = match typing {
                Typing::Dest { typed, .. } | Typing::Lookup { typed, .. } => typed,
            };
            let candidates = candidates(index, doc, headings, &words_of(&links::decode(typed)));
            let write = |c: &Candidate| suggestion_for(c, dir, doc, typing);
            candidates.iter().map(write).collect()
        }
    };
    found.truncate(MAX_SUGGESTIONS);
    found
}

/// After `#`: the sections of the file named before it, or of the open
/// document when none is.
fn sections_of_named_file(
    index: &Index,
    doc: Option<&Path>,
    own: &[Heading],
    dir: &Path,
    dest: &Range<usize>,
    typed: &str,
) -> Vec<Suggestion> {
    let (path, fragment) = typed.split_once('#').unwrap_or((typed, ""));
    let target = (!path.is_empty()).then(|| resolve_in_project(dir, &links::decode(path)));
    let headings = match &target {
        Some(target) if Some(target.as_path()) != doc => match index.file(target) {
            Some(file) => file.headings.as_slice(),
            None => return Vec::new(),
        },
        _ => own,
    };
    let fragment = fragment.to_lowercase();
    let wanted =
        |h: &&Heading| h.slug.contains(&fragment) || h.title.to_lowercase().contains(&fragment);
    let mut found: Vec<&Heading> = headings.iter().filter(wanted).collect();
    // What starts as typed comes first; otherwise the document's order.
    found.sort_by_key(|h| !h.slug.starts_with(&fragment));
    let start = dest.start + path.len() + 1;
    found
        .into_iter()
        .map(|heading| Suggestion {
            label: heading.title.clone(),
            detail: format!("#{}", heading.slug),
            range: start..dest.end,
            text: heading.slug.clone(),
            section: true,
        })
        .collect()
}

/// A file, or a section of one, that what is typed could mean.
struct Candidate<'a> {
    /// `None` for the open document itself.
    file: Option<&'a FileEntry>,
    heading: Option<&'a Heading>,
    /// Lower is a better match.
    rank: u8,
}

fn candidates<'a>(
    index: &'a Index,
    doc: Option<&Path>,
    own: &'a [Heading],
    words: &[String],
) -> Vec<Candidate<'a>> {
    let mut found = Vec::new();
    let others = index.files.iter().filter(|f| Some(f.rel.as_path()) != doc);
    for file in others {
        if matches(file, None, words) {
            found.push(Candidate {
                file: Some(file),
                heading: None,
                rank: file_rank(file, words),
            });
        }
        // Sections only once something is typed, or they'd bury the files.
        // And not the heading that names the file, which the file stands for.
        let named = |heading: &&Heading| file.title.as_deref() == Some(heading.title.as_str());
        let sections = file.headings.iter().filter(|_| !words.is_empty());
        let sections = sections.filter(|heading| !named(heading));
        found.extend(sections.filter_map(|heading| section_candidate(Some(file), heading, words)));
    }
    let sections = own.iter().filter(|_| !words.is_empty());
    found.extend(sections.filter_map(|heading| section_candidate(None, heading, words)));
    // Stable: files stay in the project's order within a rank.
    found.sort_by_key(|c| c.rank);
    found
}

fn section_candidate<'a>(
    file: Option<&'a FileEntry>,
    heading: &'a Heading,
    words: &[String],
) -> Option<Candidate<'a>> {
    let title = heading.title.to_lowercase();
    // The heading itself has to be meant, not only the file it is in.
    if !words.iter().any(|word| title.contains(word)) {
        return None;
    }
    let in_file = file.is_none_or(|file| matches(file, Some(heading), words));
    let all_here = words.iter().all(|word| title.contains(word));
    (in_file || all_here).then_some(Candidate {
        file,
        heading: Some(heading),
        rank: if title.starts_with(&words[0]) { 2 } else { 3 },
    })
}

fn file_rank(file: &FileEntry, words: &[String]) -> u8 {
    let Some(first) = words.first() else {
        return 0;
    };
    let name = file.file_name().to_lowercase();
    let title = file.title.as_deref().unwrap_or_default().to_lowercase();
    if name.starts_with(first) || title.starts_with(first) {
        0
    } else {
        1
    }
}

fn suggestion_for(c: &Candidate, dir: &Path, doc: Option<&Path>, typing: &Typing) -> Suggestion {
    let path = c.file.map(|file| links::relative(dir, &file.rel));
    let target = match (&path, c.heading) {
        (Some(path), Some(heading)) => format!("{path}#{}", heading.slug),
        (Some(path), None) => path.clone(),
        (None, Some(heading)) => format!("#{}", heading.slug),
        (None, None) => String::new(),
    };
    let name = match (c.heading, c.file) {
        (Some(heading), _) => heading.title.clone(),
        (None, Some(file)) => file.name(),
        (None, None) => String::new(),
    };
    let place = c.file.map(FileEntry::shown_path);
    let detail = match (c.heading, place) {
        (Some(_), Some(place)) => format!("section of {place}"),
        (Some(_), None) => match doc {
            Some(_) => "section of this file".to_string(),
            None => "section of this document".to_string(),
        },
        (None, place) => place.unwrap_or_default(),
    };
    let (range, text) = match typing {
        Typing::Lookup { range, .. } => (range.clone(), format!("[{name}]({target})")),
        Typing::Dest {
            label,
            dest,
            closed,
            ..
        } => {
            let close = if *closed { "" } else { ")" };
            match label.is_empty() {
                // No label yet: the name goes in as one.
                true => (
                    label.start - 1..dest.end,
                    format!("[{name}]({target}{close}"),
                ),
                false => (dest.clone(), format!("{target}{close}")),
            }
        }
    };
    Suggestion {
        label: name,
        detail,
        range,
        text,
        section: c.heading.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::{FileEntry, Index, Row, broken_links, rows, scan, suggestions};
    use crate::links::{self, Typing};

    fn index() -> Index {
        let file = |rel: &str, text: &str| FileEntry::read(rel, text);
        Index {
            files: vec![
                file(
                    "drafts/later.md",
                    "# Later\n\nSee [towers](../posts/towers.md#why-now).\n",
                ),
                file(
                    "posts/first.md",
                    "---\ntitle: How it began\n---\n\n## The start\n\n[Next](towers.md)\n",
                ),
                file(
                    "posts/towers.md",
                    "# Three towers\n\n## Why now?\n\n## The start of it\n",
                ),
                file("about.md", "Nothing much. [Gone](posts/gone.md)\n"),
            ],
            truncated: false,
        }
    }

    #[test]
    fn a_folder_is_read_with_its_titles_headings_and_links() {
        let dir = tempfile::tempdir().unwrap();
        let write = |rel: &str, text: &str| {
            let path = dir.path().join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write("Zebra.md", "# Zebra\n");
        write("about.markdown", "About [z](Zebra.md).\n");
        write("posts/b.md", "---\ntitle: B post\n---\n## Part\n");
        write("posts/2026/a.md", "# A\n");
        write("notes.txt", "not Markdown");
        write(".git/HEAD.md", "hidden");
        write("node_modules/pkg/README.md", "# Not ours\n");

        let index = scan(dir.path(), &Index::default());
        let listed: Vec<_> = index.files.iter().map(FileEntry::shown_path).collect();
        // Folders first, then files, without regard to case.
        assert_eq!(
            listed,
            [
                "posts/2026/a.md",
                "posts/b.md",
                "about.markdown",
                "Zebra.md"
            ]
        );
        assert_eq!(index.files[1].name(), "B post");
        assert_eq!(index.files[1].headings[0].slug, "part");
        assert_eq!(index.files[2].name(), "about");
        assert_eq!(index.files[2].links[0].dest, "Zebra.md");
        assert!(!index.truncated);

        // A file that changed is read again; the rest are kept as they were.
        write("Zebra.md", "# Zebra crossing\n");
        let again = scan(dir.path(), &index);
        assert_eq!(again.files[3].name(), "Zebra crossing");
        assert_eq!(again.files[..3], index.files[..3]);
    }

    #[test]
    fn the_pane_lists_each_folder_above_its_files() {
        let index = index();
        let shown = |filter: &str| -> Vec<String> {
            let line = |row: &Row| match row {
                Row::Folder { name, depth } => format!("{}{name}/", "  ".repeat(*depth)),
                Row::File { index: at, depth } => {
                    format!("{}{}", "  ".repeat(*depth), index.files[*at].file_name())
                }
            };
            rows(&index, filter).iter().map(line).collect()
        };
        assert_eq!(
            shown(""),
            [
                "drafts/",
                "  later.md",
                "posts/",
                "  first.md",
                "  towers.md",
                "about.md"
            ]
        );
        // By title as well as by name, every word.
        assert_eq!(shown("began"), ["posts/", "  first.md"]);
        assert_eq!(shown("posts tow"), ["posts/", "  towers.md"]);
        assert!(shown("nothing like it").is_empty());
    }

    #[test]
    fn files_that_link_to_a_file_are_found() {
        let index = index();
        let from: Vec<_> = index
            .backlinks(Path::new("posts/towers.md"))
            .iter()
            .map(|(file, link)| (file.shown_path(), link.dest.clone()))
            .collect();
        assert_eq!(
            from,
            [
                (
                    "drafts/later.md".to_string(),
                    "../posts/towers.md#why-now".to_string()
                ),
                ("posts/first.md".to_string(), "towers.md".to_string()),
            ]
        );
        assert!(index.backlinks(Path::new("about.md")).is_empty());
    }

    #[test]
    fn links_that_lead_nowhere_are_found() {
        let index = index();
        let text = "\
# Mine

[ok](towers.md#why-now) [web](https://example.com/x.md) [picture](a.png) [up](#mine)
[no file](gone.md) [no section](towers.md#never) [no heading](#nope) [self](later.md#nope)
";
        let parsed = links::parse(text);
        let doc = Path::new("posts/later.md");
        let broken = broken_links(&index, Some(doc), &parsed.headings, &parsed.links);
        let found: Vec<_> = broken
            .iter()
            .map(|b| (b.link.dest.as_str(), b.why.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                ("gone.md", "No file posts/gone.md"),
                ("towers.md#never", "No section #never"),
                ("#nope", "No section #nope"),
                ("later.md#nope", "No file posts/later.md"),
            ]
        );
        // A document that isn't in the project can only be held to its own
        // sections.
        let broken = broken_links(&index, None, &parsed.headings, &parsed.links);
        assert_eq!(broken.len(), 1);
        assert_eq!(broken[0].link.dest, "#nope");
    }

    /// What is offered for `text`, which has `|` at the cursor, as the
    /// document would read with each suggestion taken.
    fn offered(text: &str) -> Vec<(String, String)> {
        let cursor = text.find('|').unwrap();
        let text = text.replace('|', "");
        let typing: Typing = links::typing(&text, cursor).expect("a link being typed");
        let headings = links::parse(&text).headings;
        let doc = Path::new("posts/new.md");
        let found = suggestions(&index(), Some(doc), &headings, &typing);
        let taken = |s: &super::Suggestion| {
            let mut after = text.clone();
            after.replace_range(s.range.clone(), &s.text);
            (s.label.clone(), after)
        };
        found.iter().map(taken).collect()
    }

    #[test]
    fn files_are_offered_for_a_destination() {
        let taken = |label: &str, after: &str| (label.to_string(), after.to_string());
        // Nothing typed: every other file, none of their sections.
        let all = offered("See [it](|)");
        assert_eq!(all.len(), 4);
        assert_eq!(all[0], taken("Later", "See [it](../drafts/later.md)"));
        assert_eq!(all[1], taken("How it began", "See [it](first.md)"));
        // By name or title; the bracket is closed when it wasn't.
        assert_eq!(
            offered("See [it](beg|"),
            [taken("How it began", "See [it](first.md)")]
        );
        // A file whose name starts as typed comes before sections that have
        // the word.
        assert_eq!(
            offered("See [it](tow|)"),
            [taken("Three towers", "See [it](towers.md)")]
        );
        assert_eq!(
            offered("See [it](start|)"),
            [
                taken("The start", "See [it](first.md#the-start)"),
                taken("The start of it", "See [it](towers.md#the-start-of-it)"),
            ]
        );
        // The web is left alone.
        assert!(offered("See [it](https://exa|)").is_empty());
    }

    #[test]
    fn an_empty_label_is_filled_with_the_name() {
        assert_eq!(
            offered("See [](tow|)"),
            [(
                "Three towers".to_string(),
                "See [Three towers](towers.md)".to_string()
            )]
        );
    }

    #[test]
    fn sections_are_offered_after_a_hash() {
        let taken = |label: &str, after: &str| (label.to_string(), after.to_string());
        assert_eq!(
            offered("See [it](towers.md#|)"),
            [
                taken("Three towers", "See [it](towers.md#three-towers)"),
                taken("Why now?", "See [it](towers.md#why-now)"),
                taken("The start of it", "See [it](towers.md#the-start-of-it)"),
            ]
        );
        assert_eq!(
            offered("See [it](towers.md#wh|"),
            [taken("Why now?", "See [it](towers.md#why-now")]
        );
        // With no file named, the document's own headings, as they are now.
        assert_eq!(
            offered("# Mine\n\n## Other part\n\nSee [above](#ot|)"),
            [taken(
                "Other part",
                "# Mine\n\n## Other part\n\nSee [above](#other-part)"
            )]
        );
        assert!(offered("See [it](gone.md#|)").is_empty());
    }

    #[test]
    fn a_name_looked_up_becomes_a_plain_link() {
        let taken = |label: &str, after: &str| (label.to_string(), after.to_string());
        assert_eq!(
            offered("See [[how it|]] for more"),
            [taken(
                "How it began",
                "See [How it began](first.md) for more"
            )]
        );
        assert_eq!(
            offered("See [[why|"),
            [taken("Why now?", "See [Why now?](towers.md#why-now)")]
        );
        // A section of the document being written.
        assert_eq!(
            offered("## Closing words\n\nSee [[closing|"),
            [taken(
                "Closing words",
                "## Closing words\n\nSee [Closing words](#closing-words)"
            )]
        );
    }
}
