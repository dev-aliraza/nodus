//! Doc cards, the canvas's side (spec 24): their files as the core last
//! read them, following their changes (`ev:doc-file`), the step that puts a
//! file's card on the board or brings up the one it has, and moving and
//! taking them off.

use std::collections::HashMap;
use std::time::Duration;

use gpui::{Context, Task};
use nodus_core::{CommandError, DocCard, PutDoc};
use nodus_domain::{BoardDoc, DocFace, DocFile, js};

use super::canvas::BoardCanvas;
use crate::state::AppState;
use nodus_board::geometry::Point;

/// DOC-022: how long the status line says who changed the file.
pub const CHANGED_FOR_MS: f64 = 4000.0;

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

/// The board's docs' files, by doc id.
#[derive(Debug, Clone, Default)]
pub struct DocFiles {
    pub read: HashMap<String, ReadDoc>,
    pub changes: HashMap<String, DocChange>,
}

impl DocFiles {
    fn set(&mut self, doc: &BoardDoc, file: DocFile) {
        let face = DocFace::read(&doc.path, &file);
        self.read.insert(doc.id.clone(), ReadDoc { file, face });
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
        self.docs.set(&doc, file);
        let at = crate::parity::now_ms(cx);
        self.docs.changes.insert(doc_id, DocChange { at, by });
        cx.notify();
        // The status line goes back to its time once the change is old news.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(CHANGED_FOR_MS as u64 + 50))
                .await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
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
                    let patch = nodus_core::DocPatch {
                        x: Some(x),
                        y: Some(y),
                        ..nodus_core::DocPatch::default()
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
            self.docs.read.remove(id);
            self.docs.changes.remove(id);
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
            self.viewport_centre(nodus_board::geometry::Size {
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

    /// The selected docs' ids.
    pub(crate) fn selected_docs(&self) -> Vec<String> {
        self.selected_ids(|k| matches!(k, super::scene::NodeKind::Doc { .. }))
    }
}
