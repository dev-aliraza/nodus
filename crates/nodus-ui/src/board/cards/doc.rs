//! A doc card's face on the board (spec 24, DOC-020…DOC-022): the short
//! path and the role chip, the title, a line of preview, what's in it, and
//! a status line saying when the file was edited or who just changed it.
//! Opening it in place comes with the editor.

use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, div,
};
use nodus_domain::{DOC_BY_CLAUDE, DOC_BY_EDITOR, DOC_BY_NODUS, DocFace, DocFile};

use super::BoardEnv;
use super::anim;
use super::present::time_ago;
use crate::board::docs::{CHANGED_FOR_MS, DocChange, ReadDoc};
use crate::board::nodes::DocNode;
use crate::board::units::fu;
use crate::theme::{self, fonts, tokens::shadow};

/// DOC-020: a page's corners, not a session card's.
const RADIUS: f32 = 6.0;
/// DOC-056: a card whose file is gone, faded.
const GONE_OPACITY: f32 = 0.55;

/// What the status line says, and whether the file is gone (DOC-022,
/// DOC-056). `title` names a session by its id. Its Claude's lines come
/// with its Claude (Part 3).
pub fn status_line(
    read: Option<&ReadDoc>,
    change: Option<&DocChange>,
    now: f64,
    title: impl Fn(&str) -> Option<String>,
) -> (String, bool) {
    let Some(read) = read else {
        return (String::new(), false);
    };
    if !read.file.exists {
        return ("File not found".into(), true);
    }
    if let Some(change) = change.filter(|c| now - c.at < CHANGED_FOR_MS && c.by != DOC_BY_NODUS) {
        let said = match change.by.as_str() {
            DOC_BY_EDITOR => "Changed in your editor · up to date".to_owned(),
            DOC_BY_CLAUDE => "Changed by its Claude · up to date".to_owned(),
            session => match title(session) {
                Some(title) => format!("Changed by “{title}” · up to date"),
                None => "Changed in your editor · up to date".to_owned(),
            },
        };
        return (said, false);
    }
    let ago = time_ago(read.file.mtime, now);
    (
        if ago.is_empty() {
            String::new()
        } else {
            format!("edited {ago}")
        },
        false,
    )
}

/// The face before its file has been read: its name and role only.
pub fn unread_face(path: &str) -> DocFace {
    DocFace::read(path, &DocFile::missing())
}

/// A doc card, closed, flashing from `flash` when the board just moved to
/// it (DOC-130, DOC-132).
pub fn render(
    env: &Rc<BoardEnv>,
    node: &DocNode<'_>,
    flash: Option<Instant>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = env;
    let t = theme::tokens(cx);
    let z = node.node.zoom;
    let doc = node.doc;
    let face = node.face.clone().unwrap_or_else(|| unread_face(&doc.path));
    let (status, gone) = node.status.clone();
    let hover = window.use_keyed_state(anim::key(&doc.id, "doc-hover"), cx, |_, _| false);
    let hovered = *hover.read(cx);

    // DOC-020: hovered, a stronger edge and shadow; selected, the accent ring.
    let layers = if node.node.dragging {
        &t.shadow_lg
    } else if hovered {
        &t.shadow_md
    } else {
        &t.shadow_sm
    };
    let mut shadows = crate::views::card::shadows(layers, z);
    if node.node.selected || node.node.dragging {
        shadows.push(shadow(0.0, 0.0, 0.0, 2.0 * z, t.accent));
    }
    if let Some(flash) = super::session_card::flash_shadow(&t, flash, window) {
        shadows = flash.gpui(super::Z(z));
    }
    let edge = if hovered { t.border_strong } else { t.border };

    let chip = div()
        .flex_none()
        .px(fu(6.))
        .py(fu(1.))
        .rounded(fu(8.))
        .bg(t.bg_hover)
        .text_size(fu(10.))
        .line_height(fu(13.))
        .text_color(t.text_secondary)
        .child(face.role.as_str());
    let top = div()
        .flex()
        .items_center()
        .gap(fu(8.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_family(fonts::mono())
                .text_size(fu(11.))
                .line_height(fu(14.))
                .text_color(t.text_secondary)
                .truncate()
                .child(face.short_path.clone()),
        )
        .child(chip);
    let title = div()
        .text_size(fu(14.))
        .line_height(fu(18.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.text_primary)
        .truncate()
        .child(face.title.clone());
    let preview = face.readable.then(|| {
        let (text, color) = match &face.preview {
            Some(p) => (p.clone(), t.text_secondary),
            None => ("No text yet".to_owned(), t.text_tertiary),
        };
        div()
            .text_size(fu(11.5))
            .line_height(fu(11.5 * 1.4))
            .text_color(color)
            .line_clamp(2)
            .text_ellipsis()
            .child(text)
    });
    let summary = face.summary.clone().filter(|_| face.readable).map(|s| {
        div()
            .text_size(fu(11.))
            .line_height(fu(14.))
            .text_color(t.text_secondary)
            .truncate()
            .child(s)
    });
    // DOC-021: room is left here for its comments' count, and for its
    // Claude's `Claude is writing…`, which come with them.
    let status = div()
        .text_size(fu(11.))
        .line_height(fu(14.))
        .text_color(t.text_tertiary)
        .truncate()
        .child(status);

    let hs = hover.clone();
    // DOC-056: the face fades, not the page under it, or the ring's fill
    // would show through.
    let face = div()
        .size_full()
        .flex()
        .flex_col()
        .gap(fu(5.))
        .when(gone, |d| d.opacity(GONE_OPACITY))
        .child(top)
        .child(title)
        .children(preview)
        .children(summary)
        .child(div().flex_1())
        .child(status);
    div()
        .id(ElementId::Name(format!("doc-{}", doc.id).into()))
        .size_full()
        .px(fu(12.))
        .py(fu(11.))
        .rounded(fu(RADIUS))
        .bg(t.bg_elevated)
        .border(fu(1.))
        .border_color(edge)
        .shadow(shadows)
        .overflow_hidden()
        .on_hover(move |h, window, cx| {
            hs.update(cx, |s, _| *s = *h);
            window.refresh();
        })
        .child(face)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str, mtime: f64, exists: bool) -> ReadDoc {
        let file = DocFile {
            text: text.into(),
            mtime,
            exists,
            ..DocFile::default()
        };
        ReadDoc {
            face: DocFace::read("docs/plan.md", &file),
            file,
        }
    }

    const DAY: f64 = 86_400_000.0;

    fn line(read: Option<&ReadDoc>, change: Option<&DocChange>, now: f64) -> (String, bool) {
        status_line(read, change, now, |id| (id == "s1").then(|| "Billing spec".to_owned()))
    }

    #[test]
    fn doc_022_says_when_it_was_edited() {
        let now = 100.0 * DAY;
        let r = read("# P", now - 2.0 * DAY - 5.0, true);
        assert_eq!(line(Some(&r), None, now), ("edited 2d ago".into(), false));
        let r = read("# P", now - 10_000.0, true);
        assert_eq!(line(Some(&r), None, now).0, "edited just now");
        assert_eq!(line(None, None, now), (String::new(), false), "nothing until it's read");
    }

    #[test]
    fn doc_022_says_who_changed_it_for_4_seconds() {
        let now = 100.0 * DAY;
        let r = read("# P", now - 3.0 * DAY, true);
        let by = |by: &str, ago: f64| DocChange {
            at: now - ago,
            by: by.into(),
        };
        assert_eq!(
            line(Some(&r), Some(&by("editor", 1000.0)), now).0,
            "Changed in your editor · up to date"
        );
        assert_eq!(
            line(Some(&r), Some(&by("s1", 3999.0)), now).0,
            "Changed by “Billing spec” · up to date"
        );
        assert_eq!(
            line(Some(&r), Some(&by("claude", 0.0)), now).0,
            "Changed by its Claude · up to date"
        );
        assert_eq!(line(Some(&r), Some(&by("editor", 4000.0)), now).0, "edited 3d ago");
        assert_eq!(
            line(Some(&r), Some(&by("nodus", 0.0)), now).0,
            "edited 3d ago",
            "its own save isn't news"
        );
        assert_eq!(
            line(Some(&r), Some(&by("gone-session", 0.0)), now).0,
            "Changed in your editor · up to date"
        );
    }

    #[test]
    fn doc_056_a_file_thats_gone_says_so() {
        let r = read("", 0.0, false);
        assert_eq!(line(Some(&r), None, 5.0), ("File not found".into(), true));
        let change = DocChange {
            at: 5.0,
            by: "editor".into(),
        };
        assert_eq!(line(Some(&r), Some(&change), 5.0), ("File not found".into(), true));
    }
}
