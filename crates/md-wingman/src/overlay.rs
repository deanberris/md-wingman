//! The text the preview draws: the document's body with each finding's
//! quote made a private link (`finding:<id>`), so the Markdown view tells
//! the app when one is clicked, and where.
//!
//! The view knows places by where they are in the text it was given, so an
//! [`Overlay`] also converts between places in the body and places in that
//! text.

use std::ops::Range;

use markdown::mdast::Node;
use markdown::{ParseOptions, to_mdast};

/// The scheme of the links put around findings' quotes.
pub const SCHEME: &str = "finding:";

/// The body with its findings' quotes linked.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Overlay {
    /// The body this was made from.
    pub body: String,
    /// What the view is given.
    pub text: String,
    /// What was added, in order: where in the body, and how many bytes.
    added: Vec<(usize, usize)>,
}

/// The id of the finding a link made here points at.
pub fn finding_of(url: &str) -> Option<u64> {
    url.strip_prefix(SCHEME)?.parse().ok()
}

/// Links each quote that can be linked without changing how the body
/// reads: one lying wholly inside a single run of plain text. A quote that
/// crosses emphasis, a link, code or a block is left as it is, as is one
/// overlapping a quote already linked. `quotes` are ranges of `body`.
pub fn overlay(body: &str, quotes: &[(u64, Range<usize>)]) -> Overlay {
    let runs = plain_runs(body);
    let mut chosen: Vec<&(u64, Range<usize>)> = quotes
        .iter()
        .filter(|(_, quote)| linkable(body, quote, &runs))
        .collect();
    chosen.sort_by_key(|(_, quote)| quote.start);
    let mut text = String::with_capacity(body.len());
    let mut added = Vec::new();
    let mut done = 0;
    for (id, quote) in chosen {
        if quote.start < done {
            continue;
        }
        let close = format!("]({SCHEME}{id})");
        text.push_str(&body[done..quote.start]);
        text.push('[');
        text.push_str(&body[quote.clone()]);
        text.push_str(&close);
        added.push((quote.start, 1));
        added.push((quote.end, close.len()));
        done = quote.end;
    }
    text.push_str(&body[done..]);
    Overlay {
        body: body.to_string(),
        text,
        added,
    }
}

fn linkable(body: &str, quote: &Range<usize>, runs: &[Range<usize>]) -> bool {
    let Some(words) = body.get(quote.clone()) else {
        return false;
    };
    // Brackets would end the link early, and a blank quote has nothing to
    // click.
    if words.trim().is_empty() || words.contains(['[', ']']) {
        return false;
    }
    runs.iter()
        .any(|run| run.start <= quote.start && quote.end <= run.end)
}

/// Where the runs of plain text are in `body`: text outside links and
/// footnotes, which a link can be put around.
fn plain_runs(body: &str) -> Vec<Range<usize>> {
    let mut runs = Vec::new();
    if let Ok(root) = to_mdast(body, &ParseOptions::gfm()) {
        collect_runs(&root, &mut runs);
    }
    runs
}

fn collect_runs(node: &Node, runs: &mut Vec<Range<usize>>) {
    match node {
        Node::Link(_) | Node::LinkReference(_) | Node::FootnoteDefinition(_) => return,
        Node::Text(text) => {
            if let Some(position) = &text.position {
                runs.push(position.start.offset..position.end.offset);
            }
            return;
        }
        _ => {}
    }
    for child in node.children().into_iter().flatten() {
        collect_runs(child, runs);
    }
}

impl Overlay {
    /// Where a range of the body is in the view's text.
    pub fn to_view(&self, range: Range<usize>) -> Range<usize> {
        // A range starting where a quote does starts inside its link, and
        // one ending where a quote does ends inside it.
        let before = |at: usize, inclusive: bool| -> usize {
            let added = self.added.iter();
            added
                .filter(|(place, _)| *place < at || (inclusive && *place == at))
                .map(|(_, len)| len)
                .sum()
        };
        let start = range.start + before(range.start, true);
        let end = range.end + before(range.end, false);
        start..end.max(start)
    }

    /// Where a place in the view's text is in the body. A place inside
    /// what was added is where that was added.
    pub fn to_body_offset(&self, at: usize) -> usize {
        let mut shift = 0;
        for &(place, len) in &self.added {
            let start = place + shift;
            if at <= start {
                break;
            }
            if at < start + len {
                return place;
            }
            shift += len;
        }
        at - shift
    }

    /// Where a range of the view's text is in the body.
    pub fn to_body(&self, range: Range<usize>) -> Range<usize> {
        self.to_body_offset(range.start)..self.to_body_offset(range.end)
    }
}

#[cfg(test)]
mod tests {
    use super::{finding_of, overlay};

    fn range_of(text: &str, words: &str) -> std::ops::Range<usize> {
        let start = text.find(words).expect("the words are in the text");
        start..start + words.len()
    }

    #[test]
    fn links_a_quote_and_converts_places_both_ways() {
        let body = "The sky is green today. It rains.\n";
        let quote = range_of(body, "sky is green");
        let made = overlay(body, &[(7, quote.clone())]);
        assert_eq!(
            made.text,
            "The [sky is green](finding:7) today. It rains.\n"
        );
        let view = made.to_view(quote.clone());
        assert_eq!(&made.text[view.clone()], "sky is green");
        assert_eq!(made.to_body(view), quote);
        let later = range_of(body, "rains");
        let view = made.to_view(later.clone());
        assert_eq!(&made.text[view.clone()], "rains");
        assert_eq!(made.to_body(view), later);
        let earlier = range_of(body, "The");
        assert_eq!(made.to_view(earlier.clone()), earlier);
        assert_eq!(finding_of("finding:7"), Some(7));
        assert_eq!(finding_of("https://example.com"), None);
    }

    #[test]
    fn links_quotes_in_order_whatever_order_they_come_in() {
        let body = "One two three four.\n";
        let made = overlay(
            body,
            &[(2, range_of(body, "three")), (1, range_of(body, "One"))],
        );
        assert_eq!(made.text, "[One](finding:1) two [three](finding:2) four.\n");
        let four = made.to_view(range_of(body, "four"));
        assert_eq!(&made.text[four], "four");
    }

    #[test]
    fn leaves_alone_what_a_link_would_break() {
        let body = "Some **bold words** here, a [link text](https://example.com) and `code`.\n\n\
                    [^n]: A footnote says so.\n";
        let quotes = [
            (1, range_of(body, "Some **bold")),
            (2, range_of(body, "link text")),
            (3, range_of(body, "code")),
            (4, range_of(body, "footnote says")),
            (5, range_of(body, "here, a [link")),
        ];
        let made = overlay(body, &quotes);
        assert_eq!(made.text, body);
        assert_eq!(made.to_view(3..9), 3..9);
    }

    #[test]
    fn links_inside_emphasis_and_skips_an_overlapping_quote() {
        let body = "Some **bold words** here.\n";
        let quotes = [
            (1, range_of(body, "bold words")),
            (2, range_of(body, "words")),
        ];
        let made = overlay(body, &quotes);
        assert_eq!(made.text, "Some **[bold words](finding:1)** here.\n");
    }
}
