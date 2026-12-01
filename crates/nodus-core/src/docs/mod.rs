//! `window.api.docs` (spec 24): doc cards, the markdown files they show, and
//! following those files as they change on disk. Docs aren't on a server's
//! board yet (DOC-006).

mod files;

use std::path::Path;
use std::sync::{Arc, Weak};

use nodus_board::docs::{DocCard, DocPatch, PutDoc};
use nodus_board::geometry::Point;
use nodus_domain::{BoardDoc, DocFile, SessionStatus};

use crate::error::OnChannel;
use crate::nodus::Inner;
use crate::{CommandError, CommandResult, Nodus};

pub(crate) use files::DocFiles;

/// DOC-006.
const NOT_ON_SERVERS: &str = "Docs aren’t on server boards yet";
/// DOC-004.
const GONE: &str = "That doc is gone";

/// `window.api.docs`.
pub struct DocsApi<'a> {
    pub(crate) nodus: &'a Nodus,
}

impl DocsApi<'_> {
    /// DOC-006: every `docs:*` command fails on a server's board.
    fn local(&self, project_id: &str, channel: &'static str) -> CommandResult<()> {
        match self.nodus.route_project(project_id) {
            Some(_) => Err(CommandError::new(channel, NOT_ON_SERVERS)),
            None => Ok(()),
        }
    }

    /// `docs:put`, the step every way in shares (New doc, drops, the
    /// session tools): puts the file at `path` (DOC-005) on the board with
    /// its card's top left at `x`, `y`, moved to the nearest free spot, or,
    /// when the file has a card already, gives that one (`card: existing`)
    /// for the window to bring into view. The file needn't be there: its
    /// card says `File not found` until it is (DOC-056).
    pub async fn put(&self, project_id: &str, path: &str, x: f64, y: f64, from: Option<&str>) -> CommandResult<PutDoc> {
        self.local(project_id, "docs:put")?;
        self.nodus
            .on_core(async {
                let inner = &self.nodus.inner;
                let put = inner
                    .board
                    .put_doc(project_id, path, Point { x, y }, from)
                    .on("docs:put")?;
                if put.card == DocCard::New {
                    inner.follow_docs(project_id);
                }
                Ok(put)
            })
            .await
    }

    /// `docs:read` (DOC-004): the doc's file as the core last read it.
    pub async fn read(&self, project_id: &str, doc_id: &str) -> CommandResult<DocFile> {
        self.local(project_id, "docs:read")?;
        let inner = &self.nodus.inner;
        let doc = inner
            .board
            .doc(project_id, doc_id)
            .ok_or_else(|| CommandError::new("docs:read", GONE))?;
        let folder = inner.board.doc_folder(project_id).on("docs:read")?;
        Ok(inner.docs.file(project_id, &folder, &doc))
    }

    /// `docs:change` (DOC-004): moved, opened or folded, resized.
    pub async fn change(&self, project_id: &str, doc_id: &str, patch: &DocPatch) -> CommandResult<BoardDoc> {
        self.local(project_id, "docs:change")?;
        self.nodus
            .inner
            .board
            .change_doc(project_id, doc_id, patch)
            .on("docs:change")
    }

    /// `docs:remove` (DOC-027): the cards go, with their links and group
    /// places; the files stay as they are.
    pub async fn remove(&self, project_id: &str, doc_ids: &[String]) -> CommandResult<()> {
        self.local(project_id, "docs:remove")?;
        let inner = &self.nodus.inner;
        inner.board.remove_docs(project_id, doc_ids);
        inner.follow_docs(project_id);
        Ok(())
    }

    /// DOC-050: every doc's file read again, as the window gains focus, in
    /// case an event was missed. What changed arrives as `ev:doc-file`.
    pub async fn refresh(&self, project_id: &str) {
        if self.nodus.route_project(project_id).is_none() {
            self.nodus.inner.docs.refresh(project_id);
        }
    }
}

impl Inner {
    /// DOC-050: a local board's docs followed as the board has them now.
    pub(crate) fn follow_docs(&self, project_id: &str) {
        let Ok(folder) = self.board.doc_folder(project_id) else {
            return;
        };
        self.docs.follow(project_id, &folder, &self.board.docs(project_id));
    }

    /// DOC-053: the working session on the board whose edits include this
    /// file, if one is.
    fn session_editing(&self, project_id: &str, abs: &Path) -> Option<String> {
        let project = self.store.read(|state| state.project(project_id).cloned()).ok()?;
        let working: Vec<(String, String)> = self.store.read(|state| {
            state
                .board(project_id)
                .map(|board| {
                    nodus_board::notes::active_cards(board)
                        .filter(|n| self.status.status(&n.session_id) == SessionStatus::Working)
                        .map(|n| {
                            let folder = n.worktree().map_or_else(|| project.repo_path.clone(), |w| w.path);
                            (n.session_id.clone(), folder)
                        })
                        .collect()
                })
                .unwrap_or_default()
        });
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
        let abs = real(abs);
        working.into_iter().find_map(|(session_id, folder)| {
            let root = Path::new(&folder).ancestors().find(|dir| dir.join(".git").exists())?;
            let edited = self.board.transcripts().edited_files(&folder, &session_id);
            edited
                .iter()
                .any(|file| real(&root.join(file)) == abs)
                .then_some(session_id)
        })
    }
}

/// Who changed a doc's file, for the files' events (DOC-053).
pub(crate) fn editing_session(core: Weak<Inner>) -> files::Who {
    Arc::new(move |project_id: &str, abs: &Path| core.upgrade()?.session_editing(project_id, abs))
}
