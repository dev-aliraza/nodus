//! Rails (spec 23): work queues on the board that run tickets. A ticket is
//! the work; by default each gets a fresh Claude session of its own, in a
//! worktree of its own, that ends with a pull request and a short report
//! on the ticket. A rail draws its tickets as a small dependency diagram,
//! runs each once what it needs is done, as many at a time as its pace
//! allows, and sends finished ones along its arrows: to the next rail, to a
//! session, or onto a sticky note.
//!
//! The modules here are pure: [`order`] says what runs when, [`diagram`]
//! where each ticket is drawn, [`outputs`] what a finished ticket does,
//! [`text`] and [`brain`] what sessions are told. The core steps the rails
//! and starts their sessions.

pub mod brain;
pub mod diagram;
pub mod order;
pub mod outputs;
pub mod text;

use nodus_store::BoardState;

pub use order::Tickets;

/// TICKET-002: the board's next ticket number, kept as `lastTicket` so a
/// deleted ticket's is never given again.
pub fn take_number(board: &mut BoardState) -> u32 {
    let highest = board.tickets.values().map(|t| t.number).max().unwrap_or(0);
    board.last_ticket = board.last_ticket.max(highest) + 1;
    board.last_ticket
}

#[cfg(test)]
pub(crate) mod tests {
    use nodus_domain::{BoardRail, BoardTicket, TicketSource, TicketSourceKind, TicketStatus};
    use serde_json::Map;

    use super::*;

    /// A new rail named after its id.
    pub(crate) fn rail(id: &str) -> BoardRail {
        BoardRail::new(id, id, 0.0, 0.0, 1.0)
    }

    /// A waiting ticket, made and put on its rail in the order of its number.
    pub(crate) fn ticket(id: &str, number: u32, rail: &str) -> BoardTicket {
        BoardTicket {
            id: id.into(),
            number,
            title: format!("Ticket {number}"),
            brief: "Do it.".into(),
            done_when: Vec::new(),
            needs: Vec::new(),
            brain_needs: Default::default(),
            links: Vec::new(),
            source: TicketSource::of(TicketSourceKind::You),
            rail: rail.into(),
            status: TicketStatus::Waiting,
            since: f64::from(number) * 10.0,
            looked: false,
            tries: 0,
            reason: None,
            report: None,
            results: Default::default(),
            sessions: Vec::new(),
            worktree: None,
            copied_from: None,
            passed: Vec::new(),
            step: None,
            done_at: None,
            created_at: f64::from(number) * 10.0,
            extra: Map::new(),
        }
    }

    #[test]
    fn ticket_002_numbers_keep_counting() {
        let mut board = BoardState::default();
        assert_eq!((take_number(&mut board), take_number(&mut board)), (1, 2));
        // A ticket numbered past it, from a newer version, isn't given again.
        board.tickets.insert("t".into(), ticket("t", 9, "r"));
        assert_eq!(take_number(&mut board), 10);
        board.tickets.shift_remove("t");
        assert_eq!(take_number(&mut board), 11);
    }
}
