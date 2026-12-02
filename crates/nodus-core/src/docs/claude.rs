//! A doc's own Claude, as the core runs it (DOC-080…DOC-083, DOC-100): a
//! session of its own, started on the first ask (or idle, when the user
//! opens it first) and resumed after, so it remembers what was asked. It's
//! asked as a session is sent a prompt (16 QUEUE-013: typed in when idle,
//! resumed when stopped, queued while it works or waits), it gets its
//! playbook every time it starts (beside `Inner::rail_note`), and it stops
//! after five idle minutes, as a view's brain does (VIEW-096).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use nodus_board::docs::{claude_node, give_claude, take_back_claude};
use nodus_domain::{BoardDoc, BoardNode, DocAsk, Event, SessionStatus, ask_message, claude_playbook};
use nodus_sessions::launch::{PermissionMode, SpawnOptions};
use tokio::task::AbortHandle;

use super::{DocsApi, GONE};
use crate::nodus::{Inner, lock};
use crate::{CommandError, CommandResult};

/// DOC-081: how long its Claude sits at its prompt before it's stopped, as
/// a view's brain does (VIEW-096).
pub(crate) const IDLE: Duration = Duration::from_secs(5 * 60);
/// DOC-100: a change read this soon after its Claude's turn ended is still
/// its Claude's: the file's events are gathered for 100 ms first, and the
/// turn can end in between.
pub(crate) const TURN_TAIL: Duration = Duration::from_millis(1500);

/// DOC-081: why an ask failed.
const NOTHING_ASKED: &str = "Say what its Claude should do";

/// What `docs:ask` did: which session its Claude is, and whether the ask
/// waits for the turn under way to end (DOC-081).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocAsked {
    pub session_id: String,
    pub queued: bool,
}

/// Its Claudes' timers and turns, by session.
#[derive(Default)]
pub(crate) struct DocClaudes(Mutex<Claudes>);

#[derive(Default)]
struct Claudes {
    /// Stopping each idle one (DOC-081).
    idle: HashMap<String, AbortHandle>,
    /// When the user last typed into each idle one (VIEW-098).
    input: HashMap<String, Instant>,
    /// When each one's last turn ended (DOC-100).
    ended: HashMap<String, Instant>,
}

impl Inner {
    /// DOC-082: a doc's Claude's playbook, after `--append-system-prompt`
    /// every time its session starts; nothing for any other session.
    pub(crate) fn doc_note(&self, project_id: &str, session_id: &str) -> Option<String> {
        self.store.read(|state| {
            let board = state.board(project_id)?;
            let doc = board.docs.get(&board.nodes.get(session_id)?.doc_of()?)?;
            Some(claude_playbook(&doc.path))
        })
    }

    /// DOC-100: whether the doc whose file is at `abs` has its Claude at
    /// work, or just done.
    pub(crate) fn doc_claude_writing(&self, project_id: &str, abs: &Path) -> bool {
        let Ok(folder) = self.board.doc_folder(project_id) else {
            return false;
        };
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
        let abs = real(abs);
        let claudes: Vec<String> = self
            .board
            .docs(project_id)
            .into_iter()
            .filter(|d| real(&folder.join(&d.path)) == abs)
            .filter_map(|d| d.session_id)
            .collect();
        let claudes_ = lock(&self.doc_claudes.0);
        claudes.iter().any(|id| {
            self.status.status(id) == SessionStatus::Working
                || claudes_.ended.get(id).is_some_and(|at| at.elapsed() < TURN_TAIL)
        })
    }

    /// DOC-081: a session's status changed. When a doc's Claude's turn
    /// ends it's stopped once it has sat idle for five minutes, to be
    /// resumed when it's next asked. nodus-core calls it on every change.
    pub(crate) fn doc_claude_status(self: &std::sync::Arc<Self>, session_id: &str, status: SessionStatus, live: bool) {
        let is_claude = self.store.read(|state| {
            let project_id = state.project_id_for_session(session_id)?;
            state.board(project_id)?.nodes.get(session_id)?.doc_of()
        });
        if is_claude.is_none() {
            return;
        }
        let mut claudes = lock(&self.doc_claudes.0);
        if let Some(timer) = claudes.idle.remove(session_id) {
            timer.abort();
        }
        if status != SessionStatus::Working {
            claudes.ended.insert(session_id.to_owned(), Instant::now());
        }
        if status != SessionStatus::Done || !live {
            return;
        }
        let core = std::sync::Arc::downgrade(self);
        let id = session_id.to_owned();
        let timer = self.runtime.spawn(async move {
            tokio::time::sleep(IDLE).await;
            let Some(core) = core.upgrade() else { return };
            let quiet = {
                let mut claudes = lock(&core.doc_claudes.0);
                claudes.idle.remove(&id);
                claudes.input.get(&id).is_none_or(|at| at.elapsed() >= IDLE)
            };
            if core.status.status(&id) != SessionStatus::Done {
                return;
            }
            if quiet {
                core.host.kill(&id).await;
            } else {
                core.doc_claude_status(&id, SessionStatus::Done, core.host.is_live(&id));
            }
        });
        claudes.idle.insert(session_id.to_owned(), timer.abort_handle());
    }

    /// VIEW-098: the user typed into a session; a doc's Claude they're
    /// talking to isn't idle. nodus-core calls it on every `session:write`.
    pub(crate) fn doc_claude_input(&self, session_id: &str) {
        let mut claudes = lock(&self.doc_claudes.0);
        if claudes.idle.contains_key(session_id) {
            claudes.input.insert(session_id.to_owned(), Instant::now());
        }
    }

    /// DOC-027: the docs' Claudes stopped as their docs leave the board;
    /// their transcripts stay.
    pub(crate) fn stop_doc_claudes(&self, gone: &[BoardDoc]) {
        for id in gone.iter().filter_map(|d| d.session_id.clone()) {
            {
                let mut claudes = lock(&self.doc_claudes.0);
                if let Some(timer) = claudes.idle.remove(&id) {
                    timer.abort();
                }
                claudes.input.remove(&id);
                claudes.ended.remove(&id);
            }
            let (host, status) = (self.host.clone(), self.status.clone());
            self.runtime.spawn(async move {
                host.kill(&id).await;
                status.forget(&id);
            });
        }
    }

    /// DOC-081: a fresh Claude for a doc, on `prompt` if there is one (idle
    /// otherwise). Its node is on the board while it starts, and taken off
    /// again if it can't.
    async fn start_doc_claude(&self, project_id: &str, doc_id: &str, prompt: Option<String>) -> Result<String, String> {
        let project = self
            .store
            .read(|state| state.project(project_id).cloned())
            .map_err(|e| e.to_string())?;
        let session_id = uuid::Uuid::new_v4().to_string();
        let now = self.board.now();
        let previous = self
            .store
            .update(|state| give_claude(state.board_mut(project_id), doc_id, &session_id, now))
            .ok_or_else(|| GONE.to_owned())?;
        let spawned = self
            .spawn_session(SpawnOptions {
                session_id: session_id.clone(),
                project_id: project_id.to_owned(),
                cwd: project.repo_path,
                resume: false,
                initial_prompt: prompt,
                // DOC-080
                permission_mode: Some(PermissionMode::Auto),
                ..SpawnOptions::default()
            })
            .await;
        if let Err(err) = spawned {
            self.store
                .update(|state| take_back_claude(state.board_mut(project_id), doc_id, &session_id, previous));
            self.board_changed(project_id);
            return Err(err);
        }
        self.board_changed(project_id);
        Ok(session_id)
    }

    fn doc_claude_node(&self, project_id: &str, doc_id: &str) -> Option<BoardNode> {
        self.store
            .read(|state| claude_node(state.board(project_id)?, doc_id).cloned())
    }

    fn board_changed(&self, project_id: &str) {
        let _ = self.events.send(Event::BoardChanged {
            project_id: project_id.to_owned(),
        });
    }
}

impl DocsApi<'_> {
    /// `docs:ask` (DOC-090…DOC-093): what the user asked, sent to the doc's
    /// Claude, `text` being the doc's text as the editor has it (whose
    /// pending save the window writes first). A first ask starts its
    /// Claude on it. `Couldn’t start its Claude: <why>`.
    pub async fn ask(&self, project_id: &str, doc_id: &str, ask: &DocAsk, text: &str) -> CommandResult<DocAsked> {
        const CHANNEL: &str = "docs:ask";
        self.local(project_id, CHANNEL)?;
        let inner = &self.nodus.inner;
        let doc = inner
            .board
            .doc(project_id, doc_id)
            .ok_or_else(|| CommandError::new(CHANNEL, GONE))?;
        let message = ask_message(&doc.path, text, ask).ok_or_else(|| CommandError::new(CHANNEL, NOTHING_ASKED))?;
        let couldnt = |why: String| CommandError::new(CHANNEL, format!("Couldn’t start its Claude: {why}"));
        self.nodus
            .on_core(async {
                match inner.doc_claude_node(project_id, doc_id) {
                    None => inner
                        .start_doc_claude(project_id, doc_id, Some(message))
                        .await
                        .map(|session_id| DocAsked {
                            session_id,
                            queued: false,
                        })
                        .map_err(couldnt),
                    Some(node) => self
                        .nodus
                        .sessions()
                        .deliver(project_id, &node.session_id, &message)
                        .await
                        .map(|delivery| DocAsked {
                            queued: delivery == crate::Delivery::Queued,
                            session_id: node.session_id,
                        })
                        .map_err(|err| couldnt(err.message)),
                }
            })
            .await
    }

    /// `docs:claude` (DOC-081): the doc's Claude's session, started idle
    /// when it has none, for `Its Claude` to show.
    pub async fn claude(&self, project_id: &str, doc_id: &str) -> CommandResult<String> {
        const CHANNEL: &str = "docs:claude";
        self.local(project_id, CHANNEL)?;
        let inner = &self.nodus.inner;
        if inner.board.doc(project_id, doc_id).is_none() {
            return Err(CommandError::new(CHANNEL, GONE));
        }
        if let Some(node) = inner.doc_claude_node(project_id, doc_id) {
            return Ok(node.session_id);
        }
        self.nodus
            .on_core(async {
                inner
                    .start_doc_claude(project_id, doc_id, None)
                    .await
                    .map_err(|why| CommandError::new(CHANNEL, format!("Couldn’t start its Claude: {why}")))
            })
            .await
    }

    /// DOC-102: its Claude's last words, as COORD-020 takes them.
    pub fn claude_words(&self, project_id: &str, doc_id: &str) -> Option<String> {
        let node = self.nodus.inner.doc_claude_node(project_id, doc_id)?;
        self.nodus.inner.board.last_words(&node.session_id)
    }
}
