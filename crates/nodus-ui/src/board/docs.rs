//! Doc cards, the canvas's side (spec 24): their files as the core last
//! read them, following their changes (`ev:doc-file`), the step that puts a
//! file's card on the board or brings up the one it has, moving them,
//! opening them in place and in the session window, folding them back, and
//! taking them off.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::{Context, Global, Task};
use nodus_core::{CommandError, DocCard, DocPatch, PutDoc};
use nodus_domain::{BoardDoc, DOC_BY_CLAUDE, DOC_BY_EDITOR, DOC_BY_NODUS, DocComment, DocFace, DocFile, file_name, js};

use super::canvas::BoardCanvas;
use super::scene::NodeKind;
use crate::state::AppState;
use crate::terminal::panes::{doc_pane, pane_doc};
use nodus_board::geometry::{Point, Size};

/// DOC-022: how long the status line says who changed the file.
pub const CHANGED_FOR_MS: f64 = 4000.0;
/// DOC-033: how long the open doc's message line says something.
pub const MESSAGE_FOR_MS: f64 = 6000.0;

/// DOC-053: what an open doc's message line says when its file changed on
/// disk, for six seconds (DOC-033). Nodus's own save says nothing (DOC-055),
/// and its Claude's changes say what it did (Part 3). `title` names a
/// session by its id; one no longer on the board reads as the editor.
pub fn change_message(
    path: &str,
    change: Option<&DocChange>,
    now: f64,
    title: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let change = change.filter(|c| now - c.at < MESSAGE_FOR_MS)?;
    match change.by.as_str() {
        DOC_BY_NODUS | DOC_BY_CLAUDE => None,
        by => Some(match title(by) {
            Some(title) => format!("Changed by “{title}” · updated"),
            None => format!("{} changed in your editor · updated", file_name(path)),
        }),
    }
}

/// DOC-027: what removing docs asks, when any has comments: `(title,
/// message)` from each doc's title and how many threads it has.
pub fn remove_question(docs: &[(String, usize)]) -> Option<(String, String)> {
    let comments: usize = docs.iter().map(|(_, n)| n).sum();
    if comments == 0 {
        return None;
    }
    let title = match docs {
        [(title, _)] => format!("Remove “{title}” from the board?"),
        _ => format!("Remove {} docs from the board?", docs.len()),
    };
    let message = match (docs.len(), comments) {
        (1, 1) => "Its 1 comment goes with it. The file stays.".to_owned(),
        (1, n) => format!("Its {n} comments go with it. The file stays."),
        (_, 1) => "Their 1 comment goes with them. The files stay.".to_owned(),
        (_, n) => format!("Their {n} comments go with them. The files stay."),
    };
    Some((title, message))
}

/// The docs whose open doc takes the keyboard when it's next drawn: opened
/// just now (DOC-030), with the caret at the end, or asked to again.
#[derive(Default)]
pub struct DocFocus {
    pending: Vec<(String, bool)>,
}

impl Global for DocFocus {}

/// DOC-030: `doc_id`'s open doc takes the keyboard once it's drawn, the
/// caret going to the end of the text when it was `just_opened`.
pub fn focus_doc(doc_id: &str, just_opened: bool, cx: &mut gpui::App) {
    let focus = cx.default_global::<DocFocus>();
    match focus.pending.iter_mut().find(|(d, _)| d == doc_id) {
        Some((_, at_end)) => *at_end |= just_opened,
        None => focus.pending.push((doc_id.to_owned(), just_opened)),
    }
    cx.refresh_windows();
}

/// Whether `doc_id`'s open doc was asked to take the keyboard (and with the
/// caret at the end); asking once.
pub fn take_doc_focus(doc_id: &str, cx: &mut gpui::App) -> Option<bool> {
    let at = cx
        .try_global::<DocFocus>()?
        .pending
        .iter()
        .position(|(d, _)| d == doc_id)?;
    Some(cx.default_global::<DocFocus>().pending.remove(at).1)
}

/// A doc's file as last read, with what its face says.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadDoc {
    pub file: DocFile,
    pub face: DocFace,
}

/// When a doc's file last changed on disk while its board was up, and who
/// changed it (DOC-053): `editor`, `claude`, `nodus` or a session's id.
#[derive(Debug, Clone, PartialEq)]
pub struct DocChange {
    pub at: f64,
    pub by: String,
}

/// The board's docs' files, by doc id. A file is shared with what draws
/// it, not copied each frame.
#[derive(Debug, Clone, Default)]
pub struct DocFiles {
    pub read: HashMap<String, Rc<ReadDoc>>,
    pub changes: HashMap<String, DocChange>,
    /// DOC-084: the docs whose Claude shows beside them, while the app runs.
    pub claude_shown: HashSet<String>,
    /// DOC-111: the docs with a comment being written in their margin.
    pub drafting: HashSet<String>,
}

impl DocFiles {
    fn set(&mut self, doc: &BoardDoc, file: DocFile) {
        let face = DocFace::read(&doc.path, &file);
        self.read.insert(doc.id.clone(), Rc::new(ReadDoc { file, face }));
    }
}

impl AppState {
    /// DOC-050: the files of the docs on the board on show that haven't been
    /// read yet; those of docs that left are forgotten.
    pub(crate) fn read_doc_files(&mut self, cx: &mut Context<'_, Self>) {
        let Some(board) = self.board.as_ref() else { return };
        self.docs.read.retain(|id, _| board.docs.iter().any(|d| &d.id == id));
        let missing: Vec<BoardDoc> = board
            .docs
            .iter()
            .filter(|d| !self.docs.read.contains_key(&d.id))
            .cloned()
            .collect();
        if missing.is_empty() {
            return;
        }
        let project_id = board.project.id.clone();
        let nodus = self.nodus.clone();
        let rt = crate::board::core_rt(cx);
        cx.spawn(async move |this, cx| {
            let files = crate::board::on_core(&rt, async move {
                let mut files = Vec::new();
                for doc in missing {
                    if let Ok(file) = nodus.docs().read(&project_id, &doc.id).await {
                        files.push((doc, file));
                    }
                }
                files
            })
            .await;
            let _ = this.update(cx, |s, cx| {
                for (doc, file) in files {
                    // One a change got to first is newer.
                    if !s.docs.read.contains_key(&doc.id) {
                        // An editor from a visit before follows what changed since.
                        crate::doc_editor::file_changed(&doc.id, &file, DOC_BY_EDITOR, cx);
                        s.docs.set(&doc, file);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `ev:doc-file` (DOC-053): the card follows at once, and says who
    /// changed it for a few seconds (DOC-022).
    pub(crate) fn doc_file_changed(
        &mut self,
        project_id: &str,
        doc_id: String,
        file: DocFile,
        by: String,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(doc) = self
            .board
            .as_ref()
            .filter(|b| b.project.id == project_id)
            .and_then(|b| b.docs.iter().find(|d| d.id == doc_id))
            .cloned()
        else {
            return;
        };
        // DOC-053, DOC-054: an open doc takes the new text, merged with
        // edits not yet saved.
        crate::doc_editor::file_changed(&doc_id, &file, &by, cx);
        self.docs.set(&doc, file);
        let at = crate::parity::now_ms(cx);
        self.docs.changes.insert(doc_id, DocChange { at, by });
        cx.notify();
        // The status line goes back to its time once the change is old
        // news, and an open doc's message line clears (DOC-033).
        cx.spawn(async move |this, cx| {
            let mut waited = 0;
            for ms in [CHANGED_FOR_MS, MESSAGE_FOR_MS] {
                let ms = ms as u64 + 50;
                cx.background_executor().timer(Duration::from_millis(ms - waited)).await;
                waited = ms;
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    /// `docs:change` (DOC-004) on the board on show: there at once, then
    /// saved, rounded as the core keeps it.
    pub(crate) fn change_doc(&mut self, doc_id: &str, patch: DocPatch, cx: &mut Context<'_, Self>) {
        let Some(board) = self.board.as_mut() else { return };
        let Some(doc) = board.docs.iter_mut().find(|d| d.id == doc_id) else {
            return;
        };
        nodus_board::docs::patch_doc(doc, &patch);
        let project_id = board.project.id.clone();
        let doc_id = doc_id.to_owned();
        cx.notify();
        let nodus = self.nodus.clone();
        let rt = crate::board::core_rt(cx);
        cx.spawn(async move |_, _| {
            crate::board::on_core(&rt, async move {
                if let Err(err) = nodus.docs().change(&project_id, &doc_id, &patch).await {
                    tracing::warn!("[docs] couldn’t change {doc_id}: {err}");
                }
            })
            .await;
        })
        .detach();
    }

    /// A doc's pane on show in the session window (DOC-035).
    pub fn doc_in_window(&self, doc_id: &str) -> bool {
        self.session_window.contains(&doc_pane(doc_id))
    }

    /// DOC-084: whether a doc's Claude shows beside it (on the board, or in
    /// its pane when the window was full).
    pub fn shows_doc_claude(&self, doc_id: &str) -> bool {
        self.docs.claude_shown.contains(doc_id)
    }

    /// DOC-084: `Its Claude` pressed: it shows beside the doc, or, showing,
    /// it hides.
    pub(crate) fn toggle_doc_claude(&mut self, doc_id: &str, cx: &mut Context<'_, Self>) {
        if self.docs.claude_shown.remove(doc_id) {
            cx.notify();
            return;
        }
        // Read here, not through the editor, which reads this state.
        let claude = crate::doc_editor::find(doc_id, cx)
            .and_then(|e| e.read(cx).known_claude_id())
            .or_else(|| {
                let board = self.board.as_ref()?;
                board.docs.iter().find(|d| d.id == doc_id)?.session_id.clone()
            });
        if let Some(id) = claude.filter(|id| self.session_window.contains(id)) {
            self.close_pane(&id, cx);
            return;
        }
        self.show_doc_claude(doc_id, cx);
    }

    /// DOC-084, DOC-081: a doc's Claude shown beside it, started idle when it
    /// has none: in a pane of its own beside the doc's in the session window
    /// while there's room (SPLIT-004), else in a column beside its text.
    pub(crate) fn show_doc_claude(&mut self, doc_id: &str, cx: &mut Context<'_, Self>) {
        let Some(board) = self.board.as_ref() else { return };
        let (project_id, doc) = (board.project.id.clone(), doc_id.to_owned());
        let nodus = self.nodus.clone();
        let rt = crate::board::core_rt(cx);
        cx.spawn(async move |this, cx| {
            let asked = doc.clone();
            let claude =
                crate::board::on_core(&rt, async move { nodus.docs().claude(&project_id, &asked).await }).await;
            let _ = this.update(cx, |s, cx| match claude {
                Ok(id) => {
                    if let Some(editor) = crate::doc_editor::find(&doc, cx) {
                        editor.update(cx, |e, _| e.set_claude_id(id.clone()));
                    }
                    if s.doc_in_window(&doc) && s.session_window.has_room() {
                        s.open_beside(&id, cx);
                    } else {
                        s.docs.claude_shown.insert(doc);
                    }
                    cx.notify();
                }
                Err(err) => tracing::warn!("[docs] couldn’t show its Claude: {}", err.message),
            });
        })
        .detach();
    }

    /// DOC-111: whether a doc's comment margin shows: it has a thread, or
    /// one being written.
    pub fn shows_doc_margin(&self, doc_id: &str) -> bool {
        self.docs.drafting.contains(doc_id)
            || self
                .board
                .as_ref()
                .and_then(|b| b.docs.iter().find(|d| d.id == doc_id))
                .is_some_and(|d| !d.comments.is_empty())
    }

    /// DOC-112: a comment begun in a doc's margin, or put away.
    pub(crate) fn set_drafting(&mut self, doc_id: &str, drafting: bool, cx: &mut Context<'_, Self>) {
        let changed = if drafting {
            self.docs.drafting.insert(doc_id.to_owned())
        } else {
            self.docs.drafting.remove(doc_id)
        };
        if changed {
            cx.notify();
        }
    }

    /// DOC-110…DOC-116: a thread as the core keeps it now, there at once;
    /// `None` takes it off (resolved).
    pub(crate) fn put_comment(
        &mut self,
        doc_id: &str,
        comment_id: &str,
        comment: Option<DocComment>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(doc) = self
            .board
            .as_mut()
            .and_then(|b| b.docs.iter_mut().find(|d| d.id == doc_id))
        else {
            return;
        };
        let at = doc.comments.iter().position(|c| c.id == comment_id);
        match (comment, at) {
            (Some(comment), Some(at)) => doc.comments[at] = comment,
            (Some(comment), None) => doc.comments.push(comment),
            (None, Some(at)) => {
                doc.comments.remove(at);
            }
            (None, None) => {}
        }
        cx.notify();
    }

    /// A doc the core put on the board, there at once.
    pub(crate) fn upsert_doc(&mut self, doc: BoardDoc, cx: &mut Context<'_, Self>) {
        let Some(board) = self.board.as_mut() else { return };
        match board.docs.iter_mut().find(|d| d.id == doc.id) {
            Some(existing) => *existing = doc,
            None => board.docs.push(doc),
        }
        self.read_doc_files(cx);
        cx.notify();
    }

    /// DOC-023: docs dragged to new spots, there at once, then saved, rounded.
    pub(crate) fn move_docs(&mut self, moved: &[(String, Point)], cx: &mut Context<'_, Self>) {
        let Some(board) = self.board.as_mut() else { return };
        if moved.is_empty() {
            return;
        }
        let moved: Vec<(String, f64, f64)> = moved
            .iter()
            .map(|(id, p)| (id.clone(), js::round(p.x), js::round(p.y)))
            .collect();
        for (id, x, y) in &moved {
            if let Some(doc) = board.docs.iter_mut().find(|d| &d.id == id) {
                (doc.x, doc.y) = (*x, *y);
            }
        }
        let project_id = board.project.id.clone();
        cx.notify();
        let nodus = self.nodus.clone();
        let rt = crate::board::core_rt(cx);
        cx.spawn(async move |_, _| {
            crate::board::on_core(&rt, async move {
                for (id, x, y) in moved {
                    let patch = DocPatch {
                        x: Some(x),
                        y: Some(y),
                        ..DocPatch::default()
                    };
                    if let Err(err) = nodus.docs().change(&project_id, &id, &patch).await {
                        tracing::warn!("[docs] couldn’t move {id}: {err}");
                    }
                }
            })
            .await;
        })
        .detach();
    }

    /// DOC-050: the board's docs' files read again, as the window gains
    /// focus, in case an event was missed.
    pub(crate) fn refresh_docs(&mut self, cx: &mut Context<'_, Self>) {
        let Some(board) = self
            .board
            .as_ref()
            .filter(|b| !b.docs.is_empty() && b.project.server.is_none())
        else {
            return;
        };
        let project_id = board.project.id.clone();
        let nodus = self.nodus.clone();
        let rt = crate::board::core_rt(cx);
        cx.spawn(async move |_, _| {
            crate::board::on_core(&rt, async move { nodus.docs().refresh(&project_id).await }).await;
        })
        .detach();
        // DOC-052: committed in a terminal meanwhile, perhaps.
        crate::doc_editor::check_git(cx);
    }

    /// DOC-027: the cards go; their files stay as they are.
    pub(crate) fn remove_docs(&mut self, ids: Vec<String>, cx: &mut Context<'_, Self>) {
        let Some(board) = self.board.as_mut() else { return };
        if ids.is_empty() {
            return;
        }
        board.docs.retain(|d| !ids.contains(&d.id));
        // Links and groups that held them go too, as the core prunes them.
        board.links.retain(|l| !ids.iter().any(|id| l.touches(id)));
        for group in &mut board.groups {
            group.members.retain(|m| !ids.contains(m));
        }
        board.groups.retain(|g| g.members.len() >= 2);
        for id in &ids {
            // Its edits not yet saved go into the file first (DOC-051).
            crate::doc_editor::forget(id, cx);
            self.docs.read.remove(id);
            self.docs.changes.remove(id);
            self.docs.claude_shown.remove(id);
            self.docs.drafting.remove(id);
            crate::doc_editor::comments::forget(id, cx);
            // Its pane closes with it, and the lists drop it (SPLIT-021).
            self.session_window.remove(&doc_pane(id));
        }
        let project_id = board.project.id.clone();
        cx.notify();
        let nodus = self.nodus.clone();
        let rt = crate::board::core_rt(cx);
        cx.spawn(async move |_, _| {
            crate::board::on_core(&rt, async move {
                if let Err(err) = nodus.docs().remove(&project_id, &ids).await {
                    tracing::warn!("[docs] couldn’t remove: {err}");
                }
            })
            .await;
        })
        .detach();
    }
}

impl BoardCanvas {
    /// The step every way in shares (New doc, drops, the session tools):
    /// puts the file at `path` on the board with its card's top left at
    /// `at` (the middle of the view without one), moved to the nearest free
    /// spot, then selects it and brings it into view. When the file has a
    /// card already, that one is selected and brought into view instead
    /// (DOC-001, DOC-071).
    pub(crate) fn put_doc(
        &mut self,
        path: String,
        at: Option<Point>,
        cx: &mut Context<'_, Self>,
    ) -> Task<Result<PutDoc, CommandError>> {
        let at = at.unwrap_or_else(|| {
            self.viewport_centre(Size {
                w: BoardDoc::W,
                h: BoardDoc::H,
            })
        });
        let nodus = self.nodus(cx);
        let rt = crate::board::core_rt(cx);
        let project_id = self.project_id.clone();
        cx.spawn(async move |this, cx| {
            let put = crate::board::on_core(&rt, async move {
                nodus.docs().put(&project_id, &path, at.x, at.y, None).await
            })
            .await?;
            let shown = put.clone();
            let _ = this.update(cx, |c, cx| {
                if shown.card == DocCard::New {
                    c.state.update(cx, |s, cx| s.upsert_doc(shown.doc.clone(), cx));
                }
                c.show_node(&shown.doc.id, cx);
            });
            Ok(put)
        })
    }

    /// DOC-027: `Remove from board` or ⌫: the cards go and their files stay.
    /// Docs with comments ask first, as their comments go with them.
    pub(crate) fn remove_docs_asking(&mut self, ids: Vec<String>, cx: &mut Context<'_, Self>) {
        let docs: Vec<(String, usize)> = {
            let s = self.state.read(cx);
            ids.iter()
                .filter_map(|id| self.doc(id))
                .map(|d| {
                    let title = s
                        .docs
                        .read
                        .get(&d.id)
                        .map_or_else(|| nodus_domain::file_stem(&d.path), |r| r.face.title.clone());
                    (title, d.comment_count())
                })
                .collect()
        };
        let Some((title, message)) = remove_question(&docs) else {
            self.state.update(cx, |s, cx| s.remove_docs(ids, cx));
            return;
        };
        let ask = self.confirm(title, message, "Remove", true, cx);
        cx.spawn(async move |this, cx| {
            if ask.await.unwrap_or(false) {
                let _ = this.update(cx, |c, cx| c.state.update(cx, |s, cx| s.remove_docs(ids, cx)));
            }
        })
        .detach();
    }

    /// The selected docs' ids.
    pub(crate) fn selected_docs(&self) -> Vec<String> {
        self.selected_ids(|k| matches!(k, NodeKind::Doc { .. }))
    }

    fn doc(&self, doc_id: &str) -> Option<&BoardDoc> {
        self.board.as_ref()?.docs.iter().find(|d| d.id == doc_id)
    }

    /// DOC-024, DOC-030: a click on the card, or ↩ or `E`: it opens in
    /// place, grows to the open doc's size (the glide, `render.rs`), the
    /// board pans just enough to show it whole, and it takes the keyboard.
    /// Open already, it takes the keyboard; in a pane, its pane is focused
    /// (DOC-035).
    pub(crate) fn open_doc(&mut self, doc_id: &str, cx: &mut Context<'_, Self>) {
        let Some(doc) = self.doc(doc_id).cloned() else { return };
        if self.state.read(cx).doc_in_window(doc_id) {
            let pane = doc_pane(doc_id);
            self.state.update(cx, |s, cx| s.focus_pane(&pane, cx));
            return;
        }
        if !doc.is_open() {
            let patch = DocPatch {
                expanded: Some(true),
                ..DocPatch::default()
            };
            self.state.update(cx, |s, cx| s.change_doc(doc_id, patch, cx));
            let open = doc.open_rect();
            self.ensure_visible(Point { x: open.x, y: open.y }, Size { w: open.w, h: open.h }, cx);
        }
        focus_doc(doc_id, !doc.is_open(), cx);
    }

    /// DOC-034: `Collapse`, Esc in it, or `E`: it folds back to its card,
    /// any pending save written first (DOC-051). The caller gives the
    /// keyboard back to the board first.
    pub(crate) fn collapse_doc(&mut self, doc_id: &str, cx: &mut Context<'_, Self>) {
        crate::doc_editor::flush(doc_id, cx);
        if self.doc(doc_id).is_some_and(BoardDoc::is_open) {
            let patch = DocPatch {
                expanded: Some(false),
                ..DocPatch::default()
            };
            self.state.update(cx, |s, cx| s.change_doc(doc_id, patch, cx));
        }
    }

    /// DOC-031: resized from its edges and corners: its box saved, `w` and
    /// `h` as its text's size. The board takes the new box before letting
    /// go of the live one, or the doc would glide back to its old size.
    pub(crate) fn resize_doc(&mut self, doc_id: &str, rect: nodus_domain::Rect, cx: &mut Context<'_, Self>) {
        // DOC-031: its comment margin and its Claude's column aren't its
        // text's.
        let beside = {
            let s = self.state.read(cx);
            let margin = if s.shows_doc_margin(doc_id) {
                nodus_domain::MARGIN_W
            } else {
                0.0
            };
            let claude = if s.shows_doc_claude(doc_id) {
                BoardDoc::CLAUDE_W
            } else {
                0.0
            };
            margin + claude
        };
        let patch = DocPatch {
            x: Some(rect.x),
            y: Some(rect.y),
            w: Some(rect.w - beside),
            h: Some(rect.h),
            expanded: None,
        };
        self.state.update(cx, |s, cx| s.change_doc(doc_id, patch, cx));
        self.sync(cx);
        self.hold_rect(doc_id.to_owned(), None, cx);
    }

    /// DOC-084: `Its Claude`, from the open doc or its menu: a closed doc
    /// opens with it beside its text.
    pub(crate) fn toggle_doc_claude(&mut self, doc_id: &str, cx: &mut Context<'_, Self>) {
        let Some(doc) = self.doc(doc_id).cloned() else { return };
        let in_window = self.state.read(cx).doc_in_window(doc_id);
        if !doc.is_open() && !in_window {
            self.open_doc(doc_id, cx);
            self.state.update(cx, |s, cx| s.show_doc_claude(doc_id, cx));
            return;
        }
        self.state.update(cx, |s, cx| s.toggle_doc_claude(doc_id, cx));
    }

    /// DOC-035: `Open in the session window`: in a pane beside the panes on
    /// show while there's room, else the window on it.
    pub(crate) fn doc_to_window(&mut self, doc_id: &str, cx: &mut Context<'_, Self>) {
        self.state.update(cx, |s, cx| s.open_doc_window(doc_id, cx));
    }

    /// DOC-024, DOC-034: `E` with docs selected: a closed one among them
    /// opens (the one thing selected), else the open ones fold back. Whether
    /// it did anything.
    pub(crate) fn toggle_docs(&mut self, ids: &[String], cx: &mut Context<'_, Self>) -> bool {
        let shown: Vec<(String, bool)> = ids
            .iter()
            .filter_map(|id| self.doc(id).map(|d| (d.id.clone(), d.is_open())))
            .collect();
        match shown.as_slice() {
            [] => false,
            [(id, false)] => {
                let id = id.clone();
                self.open_doc(&id, cx);
                true
            }
            _ => {
                let open: Vec<String> = shown.into_iter().filter(|(_, o)| *o).map(|(id, _)| id).collect();
                for id in &open {
                    self.collapse_doc(id, cx);
                }
                !open.is_empty()
            }
        }
    }

    /// DOC-035, BOARD-103: a doc's pane closed: it's left open on the board,
    /// and the board pans to it.
    pub(crate) fn open_after_pane(&mut self, pane_id: &str, cx: &mut Context<'_, Self>) {
        let Some(doc) = pane_doc(pane_id).and_then(|id| self.doc(id)).cloned() else {
            return;
        };
        if !doc.is_open() {
            let (state, id) = (self.state.clone(), doc.id.clone());
            cx.defer(move |cx| {
                let patch = DocPatch {
                    expanded: Some(true),
                    ..DocPatch::default()
                };
                state.update(cx, |s, cx| s.change_doc(&id, patch, cx));
            });
        }
        let open = doc.open_rect();
        self.ensure_visible(Point { x: open.x, y: open.y }, Size { w: open.w, h: open.h }, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: f64 = 1000.0;

    fn message(by: &str, ago: f64) -> Option<String> {
        let change = DocChange {
            at: 100.0 * S - ago,
            by: by.into(),
        };
        change_message("docs/work/plan.md", Some(&change), 100.0 * S, |id| {
            (id == "s1").then(|| "Billing spec".to_owned())
        })
    }

    #[test]
    fn doc_053_says_who_changed_the_open_doc_for_six_seconds() {
        assert_eq!(
            message("editor", 0.0).as_deref(),
            Some("plan.md changed in your editor · updated")
        );
        assert_eq!(
            message("s1", 5.9 * S).as_deref(),
            Some("Changed by “Billing spec” · updated")
        );
        assert_eq!(
            message("s9", 0.0).as_deref(),
            Some("plan.md changed in your editor · updated")
        );
        assert_eq!(message("editor", 6.0 * S), None, "a message stays 6 s (DOC-033)");
        assert_eq!(message("nodus", 0.0), None, "its own save says nothing (DOC-055)");
        assert_eq!(change_message("a.md", None, 0.0, |_| None), None);
    }

    #[test]
    fn doc_027_a_doc_with_comments_asks_before_it_goes() {
        let doc = |title: &str, n: usize| (title.to_owned(), n);
        assert_eq!(remove_question(&[doc("Billing", 0)]), None, "no comments: no question");
        assert_eq!(
            remove_question(&[doc("Billing", 1)]),
            Some((
                "Remove “Billing” from the board?".to_owned(),
                "Its 1 comment goes with it. The file stays.".to_owned()
            ))
        );
        assert_eq!(
            remove_question(&[doc("Billing", 3)]).unwrap().1,
            "Its 3 comments go with it. The file stays."
        );
        assert_eq!(
            remove_question(&[doc("Billing", 2), doc("Plan", 0)]),
            Some((
                "Remove 2 docs from the board?".to_owned(),
                "Their 2 comments go with them. The files stay.".to_owned()
            ))
        );
    }
}
