//! Stepping a board's rails (RAIL-050…RAIL-069, RAIL-080…RAIL-085): what
//! their sessions did since the last step, tickets whose sessions are gone,
//! and starting what's ready.

use nodus_board::BoardError;
use nodus_domain::{BoardTicket, TicketWorktree};

use crate::Nodus;

impl Nodus {
    /// RAIL-053: one step of a board's rails, never two at once.
    pub(crate) async fn step_rails(&self, project_id: &str) {
        let _step = self.inner.rails.step.lock().await;
        let _ = project_id;
    }

    /// TICKET-015: a Claude card dropped on a rail, as a ticket it works on.
    /// With no words, its first queued message is its step, taken out of
    /// its queue.
    pub(crate) async fn take_session(
        &self,
        project_id: &str,
        rail_id: &str,
        session_id: &str,
        step: Option<&str>,
    ) -> Result<BoardTicket, BoardError> {
        let mut step = nodus_domain::js::trim(step.unwrap_or_default()).to_owned();
        let mut rest = None;
        if step.is_empty() {
            let mut queue = self.sessions().queue(session_id);
            if !queue.is_empty() {
                step = queue.remove(0).text;
                rest = Some(queue);
            }
        }
        // RAIL-071: with the card's worktree, its pull request going into
        // the repository's base.
        let project = self.inner.store.read(|state| state.project(project_id).cloned())?;
        let worktree = match self
            .inner
            .board
            .read_node(project_id, session_id)
            .and_then(|n| n.worktree())
        {
            Some(own) => self.inner.base_branch(&project).await.map(|base| TicketWorktree {
                path: own.path,
                branch: own.branch,
                base,
            }),
            None => None,
        };
        let ticket = self
            .inner
            .board
            .take_session(project_id, rail_id, session_id, &step, worktree)?;
        if let Some(rest) = rest
            && let Err(err) = self.sessions().set_queue(session_id, rest).await
        {
            tracing::warn!("[rails] couldn't take the step out of the queue: {err}");
        }
        Ok(ticket)
    }

    /// RAIL-084 `Retry`: the ticket works again in its session, told why it
    /// failed last time; one that couldn't start waits to start again.
    pub(crate) async fn retry_ticket(
        &self,
        project_id: &str,
        ticket_id: &str,
        note: Option<&str>,
    ) -> Result<(), BoardError> {
        let _step = self.inner.rails.step.lock().await;
        let retry = self.inner.board.retry_ticket(project_id, ticket_id, note)?;
        if let Some(retry) = retry {
            self.sessions()
                .deliver(project_id, &retry.session_id, &retry.prompt)
                .await
                .map_err(|err| BoardError::Start(err.message))?;
        }
        Ok(())
    }

    /// RAIL-084 `Mark done`: done as RAIL-065 has it, with what it has.
    pub(crate) async fn mark_ticket_done(&self, project_id: &str, ticket_id: &str) -> Result<BoardTicket, BoardError> {
        let _step = self.inner.rails.step.lock().await;
        self.inner.board.mark_done(project_id, ticket_id)
    }
}
