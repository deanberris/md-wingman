//! The preview: one view that keeps up with the document, knows where the
//! source is in it, and can scroll there.

use gpui_kit::{TestAppContext, px};

use super::*;
use crate::preview::Align;
use crate::workspace::ViewMode;

/// Enough paragraphs to fill the window several times over.
fn long_document() -> &'static str {
    let text: String = (0..300)
        .map(|i| format!("Paragraph number {i} of the long document.\n\n"))
        .collect();
    // `Setup` takes text that lives as long as the test.
    text.leak()
}

fn range_of(text: &str, needle: &str) -> std::ops::Range<usize> {
    let start = text.find(needle).expect("the needle is in the text");
    start..start + needle.len()
}

/// Draws frames until a requested scroll has been carried out.
fn settle(h: &Harness, cx: &mut TestAppContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        h.frame(cx);
    }
}

#[gpui_kit::test]
fn the_preview_keeps_up_with_the_document(cx: &mut TestAppContext) {
    let h = open(
        cx,
        Setup {
            text: "# Title\n\nSome *text*.",
            ..Default::default()
        },
    );
    h.click(cx, "mode-preview");
    settle(&h, cx);
    assert_eq!(
        h.read(cx, |ws, cx| ws.preview_text(cx)).trim(),
        "Title\nSome text."
    );

    h.click(cx, "mode-raw");
    h.cursor_at_end(cx);
    h.type_text(cx, " And **more**.");
    h.click(cx, "mode-preview");
    settle(&h, cx);
    assert_eq!(
        h.read(cx, |ws, cx| ws.preview_text(cx)).trim(),
        "Title\nSome text. And more."
    );

    // A change made while the preview is showing reaches it too.
    h.update(cx, |ws, window, cx| {
        ws.set_text_for_test("Other words.", window, cx)
    });
    settle(&h, cx);
    assert_eq!(
        h.read(cx, |ws, cx| ws.preview_text(cx)).trim(),
        "Other words."
    );
}

#[gpui_kit::test]
fn a_place_in_the_source_is_found_in_the_preview(cx: &mut TestAppContext) {
    let text = "---\ntitle: Towers\n---\n\n# The *three* towers\n\nThey are **very** tall.\n";
    let h = open(
        cx,
        Setup {
            text,
            ..Default::default()
        },
    );
    h.click(cx, "mode-preview");
    settle(&h, cx);
    let rendered = h.read(cx, |ws, cx| ws.preview_text(cx));
    let find = |h: &Harness, cx: &mut TestAppContext, needle: &str| {
        h.read(cx, |ws, cx| ws.preview_range(range_of(text, needle), cx))
    };

    let very = find(&h, cx, "very").expect("the word is rendered");
    assert_eq!(&rendered[very], "very");
    // Markup around the words doesn't count.
    let heading = find(&h, cx, "# The *three* towers").expect("the heading is rendered");
    assert_eq!(&rendered[heading], "The three towers");
    // Front matter is drawn apart from the text, and markup alone renders
    // nothing.
    assert_eq!(find(&h, cx, "title: Towers"), None);
    assert_eq!(find(&h, cx, "**"), None);
}

#[gpui_kit::test]
fn the_preview_scrolls_to_a_place_in_the_source(cx: &mut TestAppContext) {
    let text = long_document();
    let h = open(
        cx,
        Setup {
            text,
            ..Default::default()
        },
    );
    h.click(cx, "mode-preview");
    settle(&h, cx);
    assert_eq!(h.read(cx, |ws, _| ws.preview_scrolled()), px(0.));

    let far = range_of(text, "Paragraph number 250 ");
    h.update(cx, |ws, _, cx| {
        ws.reveal_in_preview(far, Align::Nearest, cx)
    });
    settle(&h, cx);
    let down = h.read(cx, |ws, _| ws.preview_scrolled());
    assert!(down > px(1000.), "scrolled {down:?}");

    // And back up, no further than it takes to see the place.
    let near = range_of(text, "Paragraph number 100 ");
    h.update(cx, |ws, _, cx| {
        ws.reveal_in_preview(near, Align::Nearest, cx)
    });
    settle(&h, cx);
    let up = h.read(cx, |ws, _| ws.preview_scrolled());
    assert!(px(0.) < up && up < down, "scrolled {up:?} after {down:?}");
}

#[gpui_kit::test]
fn the_preview_opens_where_the_cursor_is(cx: &mut TestAppContext) {
    let text = long_document();
    let h = open(
        cx,
        Setup {
            text,
            ..Default::default()
        },
    );
    h.cursor_at(cx, "Paragraph number 250 ");
    h.click(cx, "mode-preview");
    settle(&h, cx);
    let down = h.read(cx, |ws, _| ws.preview_scrolled());
    assert!(down > px(1000.), "scrolled {down:?}");

    // From the top of the document, it opens at the top.
    h.click(cx, "mode-raw");
    h.cursor_at(cx, "Paragraph number 0 ");
    h.click(cx, "mode-preview");
    settle(&h, cx);
    assert_eq!(h.read(cx, |ws, _| ws.preview_scrolled()), px(0.));
}

/// A long document that cites one footnote near its top, and again further
/// down, with the footnote at its end.
fn footnoted_document() -> &'static str {
    let mut text = String::from("An opening claim.[^Source] And one with none.[^missing]\n\n");
    text.push_str(long_document());
    text.push_str("Cited again here.[^source]\n\n");
    text.push_str(long_document());
    text.push_str("[^source]: Where the *claim* comes from.\n");
    text.leak()
}

#[gpui_kit::test]
fn a_footnote_reference_jumps_to_its_footnote_and_back(cx: &mut TestAppContext) {
    let text = footnoted_document();
    let h = open(
        cx,
        Setup {
            text,
            ..Default::default()
        },
    );
    h.click(cx, "mode-preview");
    settle(&h, cx);
    assert_eq!(h.read(cx, |ws, _| ws.preview_scrolled()), px(0.));

    h.click(cx, "footnote-reference-source-0");
    settle(&h, cx);
    let at_footnote = h.read(cx, |ws, _| ws.preview_scrolled());
    assert!(at_footnote > px(5000.), "scrolled {at_footnote:?}");

    // The footnote has a way back to each place that cites it.
    assert!(h.exists(cx, "footnote-back-source-0"));
    assert!(h.exists(cx, "footnote-back-source-1"));
    assert!(!h.exists(cx, "footnote-back-source-2"));
    h.click(cx, "footnote-back-source-1");
    settle(&h, cx);
    let at_second = h.read(cx, |ws, _| ws.preview_scrolled());
    assert!(
        px(1000.) < at_second && at_second < at_footnote,
        "scrolled {at_second:?} after {at_footnote:?}"
    );

    h.click(cx, "footnote-reference-source-1");
    settle(&h, cx);
    h.click(cx, "footnote-back-source-0");
    settle(&h, cx);
    assert_eq!(h.read(cx, |ws, _| ws.preview_scrolled()), px(0.));
}

#[gpui_kit::test]
fn a_reference_without_a_footnote_is_plain_text(cx: &mut TestAppContext) {
    let h = open(
        cx,
        Setup {
            text: footnoted_document(),
            ..Default::default()
        },
    );
    h.click(cx, "mode-preview");
    settle(&h, cx);
    assert!(h.exists(cx, "footnote-reference-source-0"));
    assert!(!h.exists(cx, "footnote-reference-missing-0"));
    let rendered = h.read(cx, |ws, cx| ws.preview_text(cx));
    assert!(
        rendered.contains("And one with none.[^missing]"),
        "{:?}",
        &rendered[..80]
    );
}

#[gpui_kit::test]
fn the_outline_lists_every_block_and_goes_to_it(cx: &mut TestAppContext) {
    let mut text = String::from("# Opening\n\nThe first paragraph.\n\n");
    text.push_str(long_document());
    text.push_str("## Later on\n\n> A quoted remark.\n\n- One\n- Two\n\n");
    text.push_str(long_document());
    let text: &'static str = text.leak();
    let h = open(
        cx,
        Setup {
            text,
            ..Default::default()
        },
    );
    h.click(cx, "mode-preview");
    settle(&h, cx);

    let labels = h.read(cx, |ws, _| ws.outline_labels());
    assert_eq!(
        labels[..3],
        [
            "# Opening",
            "¶ The first paragraph.",
            "¶ Paragraph number 0 of the long document."
        ]
    );
    let quote = labels
        .iter()
        .position(|l| l == "“ A quoted remark.")
        .unwrap();
    assert_eq!(labels[quote - 1], "# Later on");
    assert_eq!(labels[quote + 1], "• One");

    // Not only headings: the quote and the list are places to go.
    assert_eq!(h.read(cx, |ws, _| ws.preview_scrolled()), px(0.));
    h.update(cx, |ws, _, cx| ws.go_to_block(quote, cx));
    settle(&h, cx);
    let at_quote = h.read(cx, |ws, _| ws.preview_scrolled());
    assert!(at_quote > px(1000.), "scrolled {at_quote:?}");
    // A block already in sight is lit where it is, without scrolling.
    h.update(cx, |ws, _, cx| ws.go_to_block(quote + 1, cx));
    settle(&h, cx);
    assert_eq!(h.read(cx, |ws, _| ws.preview_scrolled()), at_quote);

    // Clicking an entry in the pane does the same.
    h.click(cx, "outline-0");
    settle(&h, cx);
    assert_eq!(h.read(cx, |ws, _| ws.preview_scrolled()), px(0.));
    h.click(cx, "outline-35");
    settle(&h, cx);
    assert!(h.read(cx, |ws, _| ws.preview_scrolled()) > px(0.));
}

#[gpui_kit::test]
fn the_outline_can_be_hidden_and_follows_the_document(cx: &mut TestAppContext) {
    let h = open(
        cx,
        Setup {
            text: "# Title\n\nSome text.\n",
            ..Default::default()
        },
    );
    // It belongs to the preview: the raw editor has none.
    assert!(!h.exists(cx, "outline-0"));
    assert!(!h.exists(cx, "toggle-outline"));
    h.click(cx, "mode-preview");
    settle(&h, cx);
    assert!(h.exists(cx, "outline-1"));

    h.click(cx, "toggle-outline");
    assert!(!h.exists(cx, "outline-0"));
    assert!(!h.read(cx, |ws, _| ws.settings.preview_outline));
    h.press(cx, &shortcut("shift-o"));
    assert!(h.exists(cx, "outline-0"));

    h.update(cx, |ws, window, cx| {
        ws.set_text_for_test("Only a paragraph now.", window, cx)
    });
    settle(&h, cx);
    assert_eq!(
        h.read(cx, |ws, _| ws.outline_labels()),
        ["¶ Only a paragraph now."]
    );

    // Nothing to list, nothing drawn.
    h.update(cx, |ws, window, cx| ws.set_text_for_test("", window, cx));
    settle(&h, cx);
    assert!(!h.exists(cx, "outline-0"));
}

const TYPOS: &str = "Their are *three* towers in teh city.\n\nThe tallest was built in 1890.\n";

#[gpui_kit::test]
fn findings_are_painted_in_the_preview_as_in_the_editor(cx: &mut TestAppContext) {
    let h = open(
        cx,
        Setup {
            text: TYPOS,
            ..Default::default()
        },
    );
    h.cursor_at(cx, "three");
    h.click(cx, "run-copy-edit");
    h.assistant.send(
        0,
        copy_edit_reply(&[("Their are", "There are"), ("teh", "the")]),
    );
    cx.run_until_parked();
    h.cursor_at(cx, "tallest");
    h.click(cx, "run-fact-check");
    h.assistant.send(
        1,
        fact_check_reply(&[("The tallest was built in 1890.", "disputed")]),
    );
    cx.run_until_parked();

    h.click(cx, "mode-preview");
    settle(&h, cx);
    let mut painted = h.read(cx, |ws, cx| ws.preview_painted(cx));
    painted.sort();
    assert_eq!(
        painted,
        ["The tallest was built in 1890.", "Their are", "teh"]
    );

    // A finding that goes away takes its paint with it.
    let id = h.finding_id(cx, "teh");
    h.update(cx, |ws, _, cx| ws.dismiss_finding(id, cx));
    settle(&h, cx);
    let painted = h.read(cx, |ws, cx| ws.preview_painted(cx));
    assert!(!painted.contains(&"teh".to_string()), "{painted:?}");
    assert_eq!(painted.len(), 2);
}

#[gpui_kit::test]
fn a_selection_in_the_preview_is_checked_there(cx: &mut TestAppContext) {
    let h = open(
        cx,
        Setup {
            text: TYPOS,
            ..Default::default()
        },
    );
    h.click(cx, "mode-preview");
    settle(&h, cx);
    h.update(cx, |ws, _, cx| ws.preview_select_all(cx));
    settle(&h, cx);
    // Clicking the button clears the selection in the text, which still
    // counts for the click.
    h.click(cx, "run-fact-check");
    assert_eq!(h.read(cx, |ws, _| ws.mode), ViewMode::Preview);
    assert_eq!(h.assistant.request_count(), 1);
    assert_eq!(h.assistant.requests()[0].1, TYPOS);

    h.assistant.send(
        0,
        fact_check_reply(&[("The tallest was built in 1890.", "false")]),
    );
    cx.run_until_parked();
    settle(&h, cx);
    assert_eq!(h.read(cx, |ws, _| ws.mode), ViewMode::Preview);
    assert_eq!(
        h.read(cx, |ws, cx| ws.preview_painted(cx)),
        ["The tallest was built in 1890."]
    );
    // The selection stands in for the cursor: its fact-checks count as
    // the ones "at the cursor".
    let id = h.finding_id(cx, "The tallest was built in 1890.");
    h.update(cx, |ws, _, cx| ws.preview_select_all(cx));
    settle(&h, cx);
    assert_eq!(h.read(cx, |ws, cx| ws.claims_at_cursor(cx)), [id]);

    // With nothing selected there's no saying which paragraph is meant, so
    // the check goes back to the editor's cursor.
    h.wait(cx, 1000);
    h.click(cx, "mode-raw");
    h.click(cx, "mode-preview");
    settle(&h, cx);
    h.wait(cx, 1000);
    h.press(cx, &shortcut("e"));
    assert_eq!(h.read(cx, |ws, _| ws.mode), ViewMode::Raw);
}

#[gpui_kit::test]
fn showing_a_finding_from_the_sidebar_scrolls_the_preview_to_it(cx: &mut TestAppContext) {
    let mut text = String::from(long_document());
    text.push_str("Their are three towers.\n");
    let text: &'static str = text.leak();
    let h = open(
        cx,
        Setup {
            text,
            ..Default::default()
        },
    );
    h.cursor_at(cx, "three towers");
    h.click(cx, "run-copy-edit");
    h.assistant
        .send(0, copy_edit_reply(&[("Their are", "There are")]));
    cx.run_until_parked();
    // Open the preview at the top.
    h.cursor_at(cx, "Paragraph number 0 ");
    h.click(cx, "mode-preview");
    settle(&h, cx);
    assert_eq!(h.read(cx, |ws, _| ws.preview_scrolled()), px(0.));

    let id = h.finding_id(cx, "Their are");
    h.update(cx, |ws, window, cx| ws.reveal_finding(id, window, cx));
    settle(&h, cx);
    assert_eq!(h.read(cx, |ws, _| ws.mode), ViewMode::Preview);
    assert!(h.read(cx, |ws, _| ws.preview_scrolled()) > px(1000.));
    // Lit for a moment on top of its own paint, then only its own.
    assert_eq!(h.read(cx, |ws, cx| ws.preview_painted(cx)).len(), 2);
    h.wait(cx, 1500);
    settle(&h, cx);
    assert_eq!(h.read(cx, |ws, cx| ws.preview_painted(cx)), ["Their are"]);
}

/// A document with a typo fixed and a claim checked, shown in the preview.
fn checked_in_the_preview(cx: &mut TestAppContext) -> Harness {
    let h = open(
        cx,
        Setup {
            text: TYPOS,
            ..Default::default()
        },
    );
    h.cursor_at(cx, "three");
    h.click(cx, "run-copy-edit");
    h.assistant
        .send(0, copy_edit_reply(&[("Their are", "There are")]));
    cx.run_until_parked();
    h.cursor_at(cx, "tallest");
    h.click(cx, "run-fact-check");
    h.assistant.send(
        1,
        fact_check_reply(&[("The tallest was built in 1890.", "disputed")]),
    );
    cx.run_until_parked();
    h.click(cx, "mode-preview");
    settle(&h, cx);
    h
}

fn bubble_button(name: &str, id: u64) -> gpui_kit::ElementId {
    gpui_kit::ElementId::NamedInteger(format!("{name}-bubble").into(), id)
}

#[gpui_kit::test]
fn a_findings_words_are_a_link_that_opens_its_bubble(cx: &mut TestAppContext) {
    let h = checked_in_the_preview(cx);
    let edit = h.finding_id(cx, "Their are");
    let claim = h.finding_id(cx, "The tallest was built in 1890.");
    let markdown = h.read(cx, |ws, cx| ws.preview_markdown(cx));
    assert!(
        markdown.contains(&format!("[Their are](finding:{edit})")),
        "{markdown}"
    );
    assert!(
        markdown.contains(&format!(
            "[The tallest was built in 1890.](finding:{claim})"
        )),
        "{markdown}"
    );
    // The preview reads as it did, and is painted where it was.
    assert_eq!(
        h.read(cx, |ws, cx| ws.preview_text(cx)).trim_end(),
        "Their are three towers in teh city.\nThe tallest was built in 1890."
    );
    let mut painted = h.read(cx, |ws, cx| ws.preview_painted(cx));
    painted.sort();
    assert_eq!(painted, ["The tallest was built in 1890.", "Their are"]);

    assert!(!h.exists(cx, "finding-bubble"));
    let at = gpui_kit::point(px(300.), px(200.));
    h.update(cx, |ws, _, cx| ws.open_bubble(claim, at, cx));
    settle(&h, cx);
    assert!(h.exists(cx, "finding-bubble"));
    assert_eq!(h.read(cx, |ws, _| ws.bubble_finding()), Some(claim));
    // A claim can be dismissed from its bubble, which goes with it.
    assert!(!h.exists(cx, bubble_button("accept", claim)));
    h.click(cx, bubble_button("dismiss", claim));
    settle(&h, cx);
    assert!(!h.exists(cx, "finding-bubble"));
    assert_eq!(h.read(cx, |ws, _| ws.bubble_finding()), None);
    assert_eq!(h.read(cx, |ws, cx| ws.preview_painted(cx)), ["Their are"]);
    let markdown = h.read(cx, |ws, cx| ws.preview_markdown(cx));
    assert!(
        !markdown.contains(&format!("finding:{claim}")),
        "{markdown}"
    );
}

#[gpui_kit::test]
fn an_edit_is_accepted_from_its_bubble_without_leaving_the_preview(cx: &mut TestAppContext) {
    let h = checked_in_the_preview(cx);
    let edit = h.finding_id(cx, "Their are");
    let at = gpui_kit::point(px(300.), px(200.));
    h.update(cx, |ws, _, cx| ws.open_bubble(edit, at, cx));
    settle(&h, cx);
    h.click(cx, bubble_button("accept", edit));
    settle(&h, cx);
    assert_eq!(h.read(cx, |ws, _| ws.mode), ViewMode::Preview);
    assert!(h.text(cx).starts_with("There are"), "{}", h.text(cx));
    assert!(!h.exists(cx, "finding-bubble"));
    let shown = h.read(cx, |ws, cx| ws.preview_text(cx));
    assert!(shown.starts_with("There are"), "{shown}");
    // The claim further on is still a link, and still painted.
    assert_eq!(
        h.read(cx, |ws, cx| ws.preview_painted(cx)),
        ["The tallest was built in 1890."]
    );
}

#[gpui_kit::test]
fn a_bubble_closes_when_the_preview_is_left(cx: &mut TestAppContext) {
    let h = checked_in_the_preview(cx);
    let edit = h.finding_id(cx, "Their are");
    let at = gpui_kit::point(px(300.), px(200.));
    h.update(cx, |ws, _, cx| ws.open_bubble(edit, at, cx));
    settle(&h, cx);
    assert!(h.exists(cx, "finding-bubble"));
    h.click(cx, "mode-raw");
    settle(&h, cx);
    assert!(!h.exists(cx, "finding-bubble"));
    h.click(cx, "mode-preview");
    settle(&h, cx);
    assert!(!h.exists(cx, "finding-bubble"));
    assert_eq!(h.read(cx, |ws, _| ws.bubble_finding()), None);
}
