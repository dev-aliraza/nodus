//! A doc's text as it reads (spec 24, DOC-040…DOC-049, DOC-056): the file's
//! markdown drawn formatted, read-only for now, in a column at most 640
//! wide; or as raw markdown (`M↓`, DOC-047). The open doc on the board and
//! its pane in the session window both draw it, and the editor will draw
//! its lines with [`lines::line`], all but the caret's.

pub mod lines;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, ElementId, FontWeight, Global, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div,
};
use nodus_domain::DocFile;
use nodus_domain::markdown::md_lines;

use crate::board::units::fu;
use crate::theme::tokens::Tokens;

/// DOC-040: the text's column: at most this wide, centred.
pub const COLUMN: f32 = 640.0;
/// DOC-040: space above the text, at its sides and below it.
const ABOVE: f32 = 26.0;
const SIDES: f32 = 30.0;
const BELOW: f32 = 60.0;

/// DOC-047: the docs showing their raw markdown, while the app runs.
#[derive(Default)]
pub struct DocModes {
    raw: HashSet<String>,
}

impl Global for DocModes {}

/// DOC-047: whether a doc shows its raw markdown.
pub fn shows_raw(doc_id: &str, cx: &App) -> bool {
    cx.try_global::<DocModes>().is_some_and(|m| m.raw.contains(doc_id))
}

/// DOC-047: `M↓` pressed: the raw markdown, or the doc as it reads.
pub fn toggle_raw(doc_id: &str, cx: &mut App) {
    let modes = cx.default_global::<DocModes>();
    if !modes.raw.remove(doc_id) {
        modes.raw.insert(doc_id.to_owned());
    }
    cx.refresh_windows();
}

/// DOC-064: the line each doc's caret is to start on (from 0) when the
/// editor next takes the keyboard, instead of the end of its text
/// (DOC-030): a new doc's third.
#[derive(Default)]
pub struct DocCarets {
    lines: HashMap<String, usize>,
}

impl Global for DocCarets {}

/// DOC-064: `doc_id`'s caret starts at the start of `line` when its editor
/// next takes the keyboard.
pub fn start_caret_on(doc_id: &str, line: usize, cx: &mut App) {
    cx.default_global::<DocCarets>().lines.insert(doc_id.to_owned(), line);
}

/// The line `doc_id`'s caret was asked to start on, if it was; asking once.
pub fn take_caret_line(doc_id: &str, cx: &mut App) -> Option<usize> {
    cx.try_global::<DocCarets>()?;
    cx.default_global::<DocCarets>().lines.remove(doc_id)
}

/// The byte offset where `line` (from 0) starts in `text`; its end when it
/// has fewer lines.
pub fn line_start(text: &str, line: usize) -> usize {
    if line == 0 {
        return 0;
    }
    text.match_indices('\n')
        .nth(line - 1)
        .map_or(text.len(), |(at, _)| at + 1)
}

/// DOC-049: why a file that's there can't be edited here, if it can't.
pub fn unreadable(file: &DocFile) -> Option<&'static str> {
    if file.too_large {
        Some("This file is too large to edit here (over 2 MB).")
    } else if file.not_text {
        Some("This file isn’t UTF-8 text, so it can’t be edited here.")
    } else {
        None
    }
}

/// DOC-056: what an open doc says when its file isn't there.
pub fn gone_text(path: &str) -> String {
    format!("{path} isn’t there any more. It may have been moved or deleted, or be on another branch.")
}

/// What to do from the doc's text: take its card off the board (DOC-056).
pub type OnRemove = Rc<dyn Fn(&mut Window, &mut App)>;

/// The doc's text, drawn: its file as last read (`None` until it is), as
/// it reads or as raw markdown, filling its place and scrolling in it.
/// `on_remove` is the `Remove from board` a doc whose file is gone shows.
pub fn page(
    id: impl Into<ElementId>,
    path: &str,
    file: Option<&DocFile>,
    raw: bool,
    on_remove: Option<OnRemove>,
    t: &Tokens,
) -> AnyElement {
    let id = id.into();
    let Some(file) = file else {
        return div().id(id).size_full().into_any_element();
    };
    if !file.exists {
        return gone(id, path, on_remove, t);
    }
    let note = unreadable(file).map(|why| {
        div()
            .w_full()
            .mb(fu(10.))
            .text_size(fu(12.5))
            .line_height(fu(18.))
            .text_color(t.text_tertiary)
            .child(why)
    });
    let text = &file.text;
    let rows: Vec<AnyElement> = if raw || note.is_some() {
        // DOC-047: every line as written, a final line break making no line.
        let body = text.strip_suffix('\n').unwrap_or(text);
        body.split('\n')
            .map(|l| lines::raw_line(l.strip_suffix('\r').unwrap_or(l), t))
            .collect()
    } else {
        md_lines(text).iter().map(|l| lines::line(text, l, false, t)).collect()
    };
    div()
        .id(id)
        .size_full()
        .overflow_y_scroll()
        .child(
            div().w_full().pt(fu(ABOVE)).px(fu(SIDES)).pb(fu(BELOW)).child(
                div()
                    .w_full()
                    .max_w(fu(COLUMN))
                    .mx_auto()
                    .flex()
                    .flex_col()
                    .text_color(t.text_primary)
                    .children(note)
                    .children(rows),
            ),
        )
        .into_any_element()
}

/// DOC-056: the file isn't there: says so, with `Remove from board`.
fn gone(id: ElementId, path: &str, on_remove: Option<OnRemove>, t: &Tokens) -> AnyElement {
    let button = on_remove.map(|remove| {
        div()
            .id("doc-gone-remove")
            .px(fu(12.))
            .h(fu(28.))
            .flex()
            .items_center()
            .rounded(fu(6.))
            .border(fu(1.))
            .border_color(t.border_strong)
            .bg(t.bg_elevated)
            .text_size(fu(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.text_primary)
            .hover(|d| d.bg(t.bg_hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                remove(window, cx);
            })
            .child("Remove from board")
    });
    div()
        .id(id)
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(fu(14.))
        .px(fu(40.))
        .child(
            div()
                .max_w(fu(420.))
                .text_center()
                .text_size(fu(13.))
                .line_height(fu(19.))
                .text_color(t.text_secondary)
                .child(SharedString::from(gone_text(path))),
        )
        .children(button)
        .into_any_element()
}

/// DOC-033: the doc's message line: 30 tall with a hairline above it,
/// empty until something is said.
pub fn message_line(message: Option<&str>, t: &Tokens) -> AnyElement {
    div()
        .flex_none()
        .w_full()
        .h(fu(30.))
        .px(fu(14.))
        .flex()
        .items_center()
        .border_t(fu(1.))
        .border_color(t.separator)
        .text_size(fu(12.))
        .text_color(t.text_secondary)
        .when_some(message, |d, m| {
            d.child(div().truncate().child(SharedString::from(m.to_owned())))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_049_says_why_a_file_cant_be_edited() {
        let big = DocFile {
            exists: true,
            too_large: true,
            ..DocFile::default()
        };
        assert_eq!(
            unreadable(&big),
            Some("This file is too large to edit here (over 2 MB).")
        );
        let binary = DocFile {
            exists: true,
            not_text: true,
            ..DocFile::default()
        };
        assert_eq!(
            unreadable(&binary),
            Some("This file isn’t UTF-8 text, so it can’t be edited here.")
        );
        assert_eq!(unreadable(&DocFile::default()), None);
    }

    #[test]
    fn doc_064_finds_where_a_new_docs_caret_starts() {
        let intent = nodus_board::docs::new_doc_text(nodus_board::docs::NewDocKind::Intent, "Saved searches");
        let at = line_start(&intent, nodus_board::docs::NEW_DOC_CARET_LINE);
        assert_eq!(&intent[..at], "# Saved searches\n\n");
        assert_eq!(&intent[at..at + 2], "\n\n", "on the blank line above the first section");
        let blank = "# Saved searches\n\n";
        assert_eq!(line_start(blank, 2), blank.len());
        assert_eq!(line_start(blank, 0), 0);
        assert_eq!(line_start("one line", 5), 8);
    }

    #[test]
    fn doc_056_says_the_file_is_gone() {
        assert_eq!(
            gone_text("docs/plan.md"),
            "docs/plan.md isn’t there any more. It may have been moved or deleted, or be on another branch."
        );
    }
}
