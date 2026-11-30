//! What a rail's arrows do with a ticket done on it, the board's side
//! (RAIL-100…RAIL-106): moved or copied to the next rail, a line added to a
//! sticky note, and the messages a linked Claude card is to get, which the
//! core delivers.

use nodus_domain::{SessionKind, Transfer};

use super::outputs::{Moved, add_line, copy_ticket, move_ticket, note_line, outputs_of};
use super::text;
use crate::board::Board;
use crate::cards::set;

/// A message a rail's arrow sends a Claude card (RAIL-105).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RailMessage {
    pub session_id: String,
    pub text: String,
}

impl Board {
    /// RAIL-100: a ticket done on its rail sent along the links that rail
    /// holds at their `from` end, oldest first: to a rail it moves or copies
    /// (RAIL-103, RAIL-104), to a free sticky note it adds a line (RAIL-106),
    /// and to a Claude card on the board it sends a message, given back for
    /// the core to deliver (RAIL-105). Links to anything else do nothing,
    /// and a rail with none keeps the ticket, done. Nothing for a ticket
    /// that isn't done.
    pub fn send_along(&self, project_id: &str, ticket_id: &str) -> Vec<RailMessage> {
        let now = self.now();
        let mut changed = false;
        let messages = self.store.update(|state| {
            let board = state.board_mut(project_id);
            let Some(ticket) = board.tickets.get(ticket_id).filter(|t| t.is_done()).cloned() else {
                return Vec::new();
            };
            let Some(rail) = board.rails.get(&ticket.rail).cloned() else {
                return Vec::new();
            };
            let links: Vec<_> = outputs_of(board.links.values(), &rail.id)
                .into_iter()
                .cloned()
                .collect();
            let mut messages = Vec::new();
            let mut moved = false;
            for link in links {
                let Some(to) = link.to.node.as_deref() else {
                    continue;
                };
                if board.rails.contains_key(to) {
                    changed = true;
                    match link.transfer.unwrap_or(Transfer::Move) {
                        // A ticket can't be in two places: only one move.
                        Transfer::Move if !moved => {
                            moved = move_ticket(board, ticket_id, to, now) == Some(Moved::On);
                        }
                        Transfer::Move => {}
                        Transfer::Copy => {
                            copy_ticket(board, ticket_id, to, now);
                        }
                    }
                } else if let Some(node) = board.nodes.get(to) {
                    // A card that's archived, a terminal, or gone gets nothing.
                    if !node.archived && node.kind != Some(SessionKind::Terminal) {
                        messages.push(RailMessage {
                            session_id: to.to_owned(),
                            text: text::rail_message(&rail, &ticket),
                        });
                    }
                } else if let Some(note) = board.notes.get_mut(to)
                    && !set(note.session_id.as_deref())
                    && let Some(text) = add_line(&note.text, &note_line(&ticket))
                {
                    note.text = text;
                    changed = true;
                }
            }
            messages
        });
        if changed {
            self.rails_changed(project_id);
        }
        messages
    }
}
