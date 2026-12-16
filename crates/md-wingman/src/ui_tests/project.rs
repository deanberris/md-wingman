//! A folder of Markdown files as a project: the Files pane, going from
//! file to file, links between them, and the suggestions for a link being
//! written.

use std::fs;
use std::path::PathBuf;

use gpui_kit::TestAppContext;
use gpui_kit::component::input::GoToDefinition;
use tempfile::TempDir;

use super::*;
use crate::workspace::ViewMode;

const FIRST: &str = "\
---
title: How it began
---

It began small. See [the towers](towers.md#why-now), or [the web](https://example.com).

## The start

Nothing yet.
";

const TOWERS: &str = "\
# Three towers

There are three. [Back to the start](first.md), or [nowhere](gone.md).

## Why now?

Because. Also [above](#three-towers) and [not here](#never).
";

/// A folder of posts, and a window with it open.
fn open_folder(cx: &mut TestAppContext) -> (Harness, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let write = |rel: &str, text: &str| {
        let path = dir.path().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write("posts/first.md", FIRST);
    write("posts/towers.md", TOWERS);
    write(
        "about.md",
        "About this site. [Start here](posts/first.md).\n",
    );
    write("notes.txt", "Not Markdown.\n");
    let h = open(cx, Setup::default());
    let root = dir.path().to_path_buf();
    h.update(cx, |ws, _, cx| ws.open_project(root, cx));
    settle(&h, cx);
    (h, dir)
}

/// Lets the folder be read and the window draw what was found.
fn settle(h: &Harness, cx: &mut TestAppContext) {
    cx.run_until_parked();
    h.frame(cx);
    cx.run_until_parked();
    h.frame(cx);
}

fn open_file(h: &Harness, cx: &mut TestAppContext, rel: &str) {
    h.click(cx, format!("file-{rel}"));
    settle(h, cx);
}

fn document(h: &Harness, cx: &mut TestAppContext) -> Option<PathBuf> {
    h.read(cx, |ws, _| ws.document_in_project())
}

fn selected(h: &Harness, cx: &mut TestAppContext) -> String {
    h.read(cx, |ws, cx| {
        let range = ws.editor().read(cx).selected_range();
        ws.text(cx)[range].to_string()
    })
}

/// What the suggestion menu offers, when it is open.
fn offered(h: &Harness, cx: &mut TestAppContext) -> Vec<String> {
    h.frame(cx);
    h.read(cx, |ws, cx| {
        let menu = ws.editor().read(cx).completion_menu_state();
        let labels = menu.items.iter().map(|item| item.label.clone());
        labels.filter(|_| menu.open).collect()
    })
}

fn type_and_settle(h: &Harness, cx: &mut TestAppContext, text: &str) {
    for c in text.chars() {
        h.type_text(cx, &c.to_string());
    }
    settle(h, cx);
}

#[gpui_kit::test]
fn a_folder_opens_with_its_files_listed(cx: &mut TestAppContext) {
    let (h, _dir) = open_folder(cx);
    assert!(h.exists(cx, "files-pane"));
    assert_eq!(
        h.read(cx, |ws, cx| ws.listed_files(cx)),
        ["posts/", "first.md", "towers.md", "about.md"]
    );
    // Nothing was opened or changed by opening the folder.
    assert_eq!(h.text(cx), "");
    assert_eq!(document(&h, cx), None);

    open_file(&h, cx, "posts/first.md");
    assert_eq!(h.text(cx), FIRST);
    assert_eq!(document(&h, cx), Some("posts/first.md".into()));

    // The pane can be put away and brought back.
    h.click(cx, "toggle-files");
    assert!(!h.exists(cx, "files-pane"));
    h.click(cx, "toggle-files");
    assert!(h.exists(cx, "files-pane"));
}

#[gpui_kit::test]
fn the_filter_narrows_the_files_by_name_or_title(cx: &mut TestAppContext) {
    let (h, _dir) = open_folder(cx);
    h.update(cx, |ws, window, cx| ws.filter_files("began", window, cx));
    assert_eq!(
        h.read(cx, |ws, cx| ws.listed_files(cx)),
        ["posts/", "first.md"]
    );
    h.update(cx, |ws, window, cx| ws.filter_files("zzz", window, cx));
    assert!(h.read(cx, |ws, cx| ws.listed_files(cx)).is_empty());
}

#[gpui_kit::test]
fn unsaved_changes_are_kept_when_another_file_is_clicked(cx: &mut TestAppContext) {
    let (h, dir) = open_folder(cx);
    open_file(&h, cx, "about.md");
    h.cursor_at_end(cx);
    h.type_text(cx, "More.");
    open_file(&h, cx, "posts/first.md");
    assert_eq!(document(&h, cx), Some("about.md".into()));
    assert!(h.text(cx).ends_with("More."));
    assert_eq!(
        h.notice(cx),
        "Save your changes before opening another file"
    );
    // Nothing was written behind the writer's back.
    let on_disk = fs::read_to_string(dir.path().join("about.md")).unwrap();
    assert!(!on_disk.contains("More."));

    h.press(cx, &shortcut("s"));
    open_file(&h, cx, "posts/first.md");
    assert_eq!(document(&h, cx), Some("posts/first.md".into()));
}

#[gpui_kit::test]
fn a_link_is_followed_to_the_section_it_names_and_back(cx: &mut TestAppContext) {
    let (h, _dir) = open_folder(cx);
    open_file(&h, cx, "posts/first.md");
    h.cursor_at(cx, "the towers");
    h.press(cx, "alt-enter");
    settle(&h, cx);
    assert_eq!(document(&h, cx), Some("posts/towers.md".into()));
    assert_eq!(selected(&h, cx), "## Why now?");

    // A section of the same file.
    h.cursor_at(cx, "#three-towers");
    h.press(cx, "alt-enter");
    assert_eq!(selected(&h, cx), "# Three towers");

    h.press(cx, &shortcut("alt-left"));
    settle(&h, cx);
    assert_eq!(document(&h, cx), Some("posts/first.md".into()));
}

#[gpui_kit::test]
fn the_editor_treats_a_link_as_a_place_to_go(cx: &mut TestAppContext) {
    let (h, _dir) = open_folder(cx);
    open_file(&h, cx, "about.md");
    // What ⌘-click does, from the keyboard.
    h.cursor_at(cx, "Start here");
    h.with_window(cx, |window, cx| {
        window.dispatch_action(Box::new(GoToDefinition), cx)
    });
    settle(&h, cx);
    assert_eq!(document(&h, cx), Some("posts/first.md".into()));
}

#[gpui_kit::test]
fn a_link_that_leads_nowhere_says_so(cx: &mut TestAppContext) {
    let (h, _dir) = open_folder(cx);
    open_file(&h, cx, "posts/towers.md");
    h.cursor_at(cx, "nowhere");
    h.press(cx, "alt-enter");
    assert_eq!(document(&h, cx), Some("posts/towers.md".into()));
    assert!(
        h.notice(cx).starts_with("There's no file at"),
        "{}",
        h.notice(cx)
    );
    h.cursor_at(cx, "not here");
    h.press(cx, "alt-enter");
    assert_eq!(h.notice(cx), "There's no section #never here");
    h.cursor_at(cx, "There are");
    h.press(cx, "alt-enter");
    assert_eq!(h.notice(cx), "Put the cursor in a link to follow it");
}

#[gpui_kit::test]
fn a_link_in_the_preview_opens_the_other_file_there(cx: &mut TestAppContext) {
    let (h, _dir) = open_folder(cx);
    open_file(&h, cx, "posts/first.md");
    h.click(cx, "mode-preview");
    settle(&h, cx);
    // What a click on the link does.
    h.update(cx, |ws, window, cx| {
        ws.follow_link("towers.md#why-now", window, cx)
    });
    settle(&h, cx);
    assert_eq!(document(&h, cx), Some("posts/towers.md".into()));
    assert_eq!(h.read(cx, |ws, _| ws.mode), ViewMode::Preview);
    let text = h.read(cx, |ws, cx| ws.preview_text(cx));
    assert!(text.contains("Three towers"), "{text}");
}

#[gpui_kit::test]
fn the_pane_says_what_links_here_and_what_leads_nowhere(cx: &mut TestAppContext) {
    let (h, _dir) = open_folder(cx);
    open_file(&h, cx, "posts/first.md");
    assert!(h.exists(cx, "linked-from-about.md"));
    assert!(h.exists(cx, "linked-from-posts/towers.md"));
    assert!(!h.exists(cx, "broken-link-0"));

    // To where the other file makes the link.
    h.click(cx, "linked-from-posts/towers.md");
    settle(&h, cx);
    assert_eq!(document(&h, cx), Some("posts/towers.md".into()));
    assert_eq!(selected(&h, cx), "[Back to the start](first.md)");

    let broken = h.read(cx, |ws, _| {
        let broken = ws.project.broken.iter();
        broken
            .map(|b| format!("{} · {}", b.link.dest, b.why))
            .collect::<Vec<_>>()
    });
    assert_eq!(
        broken,
        [
            "gone.md · No file posts/gone.md",
            "#never · No section #never"
        ]
    );
    h.click(cx, "broken-link-1");
    assert_eq!(selected(&h, cx), "[not here](#never)");

    // Mending the link takes it off the list as it's typed.
    h.select(cx, "#never");
    h.type_text(cx, "#why-now");
    assert!(h.exists(cx, "broken-link-0"));
    assert!(!h.exists(cx, "broken-link-1"));
}

#[gpui_kit::test]
fn files_are_offered_while_a_link_is_written(cx: &mut TestAppContext) {
    let (h, _dir) = open_folder(cx);
    open_file(&h, cx, "about.md");
    h.cursor_at_end(cx);
    type_and_settle(&h, cx, "See [the post](");
    assert_eq!(offered(&h, cx), ["How it began", "Three towers"]);
    type_and_settle(&h, cx, "tow");
    assert_eq!(offered(&h, cx), ["Three towers"]);
    h.press(cx, "enter");
    settle(&h, cx);
    assert!(
        h.text(cx).ends_with("See [the post](posts/towers.md)"),
        "{}",
        h.text(cx)
    );
    assert!(offered(&h, cx).is_empty());
}

#[gpui_kit::test]
fn sections_are_offered_after_the_hash(cx: &mut TestAppContext) {
    let (h, _dir) = open_folder(cx);
    open_file(&h, cx, "posts/first.md");
    h.cursor_at_end(cx);
    type_and_settle(&h, cx, "See [why](towers.md#");
    assert_eq!(offered(&h, cx), ["Three towers", "Why now?"]);
    type_and_settle(&h, cx, "wh");
    assert_eq!(offered(&h, cx), ["Why now?"]);
    h.press(cx, "enter");
    settle(&h, cx);
    assert!(
        h.text(cx).ends_with("See [why](towers.md#why-now)"),
        "{}",
        h.text(cx)
    );
}

#[gpui_kit::test]
fn a_name_looked_up_is_written_as_a_plain_link(cx: &mut TestAppContext) {
    let (h, _dir) = open_folder(cx);
    open_file(&h, cx, "about.md");
    h.cursor_at_end(cx);
    type_and_settle(&h, cx, "Read [[how it");
    assert_eq!(offered(&h, cx), ["How it began"]);
    h.press(cx, "enter");
    settle(&h, cx);
    let text = h.text(cx);
    assert!(
        text.contains("Read [How it began](posts/first.md)"),
        "{text}"
    );
    // Nothing of the brackets is left, the ones the editor closed included.
    assert!(!text.contains("[[") && !text.contains("]]"), "{text}");
    // The document knows it was changed.
    assert!(h.read(cx, |ws, _| ws.is_dirty()));
}

#[gpui_kit::test]
fn writing_is_not_interrupted_where_no_link_is_being_written(cx: &mut TestAppContext) {
    let (h, _dir) = open_folder(cx);
    open_file(&h, cx, "about.md");
    h.cursor_at_end(cx);
    type_and_settle(&h, cx, "The towers began as [a note] and (an aside");
    assert!(offered(&h, cx).is_empty());
    // Enter is a line break, as ever.
    h.press(cx, "enter");
    type_and_settle(&h, cx, "See [it](https://exa");
    assert!(offered(&h, cx).is_empty());
    // (The editor closes the bracket itself.)
    let text = h.text(cx);
    assert!(
        text.contains("and (an aside\nSee [it](https://exa"),
        "{text}"
    );
}

#[gpui_kit::test]
fn sections_of_a_document_with_no_folder_are_still_offered(cx: &mut TestAppContext) {
    let h = open(
        cx,
        Setup {
            text: "# Notes\n\n## Later on\n\n",
            ..Default::default()
        },
    );
    assert!(!h.exists(cx, "files-pane"));
    assert!(!h.exists(cx, "toggle-files"));
    h.cursor_at_end(cx);
    type_and_settle(&h, cx, "See [below](#la");
    assert_eq!(offered(&h, cx), ["Later on"]);
    h.press(cx, "enter");
    settle(&h, cx);
    assert!(
        h.text(cx).ends_with("See [below](#later-on)"),
        "{}",
        h.text(cx)
    );
}

#[gpui_kit::test]
fn saving_tells_the_project_of_new_sections(cx: &mut TestAppContext) {
    let (h, _dir) = open_folder(cx);
    open_file(&h, cx, "posts/towers.md");
    h.cursor_at_end(cx);
    h.type_text(cx, "\n## The fourth tower\n");
    h.press(cx, &shortcut("s"));
    settle(&h, cx);
    open_file(&h, cx, "about.md");
    h.cursor_at_end(cx);
    type_and_settle(&h, cx, "[[fourth");
    assert_eq!(offered(&h, cx), ["The fourth tower"]);
}

#[gpui_kit::test]
fn a_new_document_is_saved_into_the_folder_by_default(cx: &mut TestAppContext) {
    let (h, dir) = open_folder(cx);
    h.type_text(cx, "# Brand new\n");
    h.press(cx, &shortcut("s"));
    let path = dir.path().join("new.md");
    cx.simulate_new_path_selection(|suggested| {
        assert_eq!(suggested, dir.path());
        Some(path.clone())
    });
    settle(&h, cx);
    assert_eq!(document(&h, cx), Some("new.md".into()));
    assert!(
        h.read(cx, |ws, cx| ws.listed_files(cx))
            .contains(&"new.md".to_string())
    );
}

#[gpui_kit::test]
fn the_last_folder_comes_back_at_launch(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("only.md"), "# Only\n").unwrap();
    let settings = Settings {
        project: Some(dir.path().to_path_buf()),
        ..Default::default()
    };
    let h = open(
        cx,
        Setup {
            settings,
            ..Default::default()
        },
    );
    settle(&h, cx);
    assert_eq!(h.read(cx, |ws, cx| ws.listed_files(cx)), ["only.md"]);
    // The editor is where the writing starts, as without a folder.
    h.type_text(cx, "Words.");
    assert_eq!(h.text(cx), "Words.");
}

#[gpui_kit::test]
fn a_folder_that_is_gone_is_not_opened(cx: &mut TestAppContext) {
    let settings = Settings {
        project: Some("/nowhere/that/exists".into()),
        ..Default::default()
    };
    let h = open(
        cx,
        Setup {
            settings,
            ..Default::default()
        },
    );
    settle(&h, cx);
    assert!(!h.exists(cx, "files-pane"));
    assert_eq!(h.notice(cx), "");
}
