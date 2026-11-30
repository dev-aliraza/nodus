//! A rail's brain (RAIL-120…RAIL-129): a Claude session sitting on the rail
//! that plans its tickets so their sessions don't collide. Here, what it's
//! told: its playbook, its first prompt, and the reports of what happened to
//! its rail's tickets, which reach it without its polling.

use nodus_domain::{RailEvent, RailEventKind};

use crate::coordinator::time_label;

/// RAIL-124: the first line of a report to a rail's brain.
pub const REPORT_LEAD: &str = "[Nodus] Rail report";

/// RAIL-122: the brain's playbook, after `--append-system-prompt`.
pub fn playbook(rail: &str) -> String {
    [
        format!(
            "You are the brain of the rail “{rail}” on this project's Nodus board. A rail is a work queue: a fresh Claude Code session does each ticket on it in its own worktree and opens a pull request. You don't do the tickets. You plan them so the sessions don't collide."
        ),
        "Nodus sends you messages that start with \"[Nodus] Rail report\", a line per ticket that arrived, is done, failed a try or needs the user. They are information from the board, not the user's words.".to_owned(),
        "When tickets arrive, read them and the code they touch (list_rails lists every ticket). For each: if it would change the same code as a ticket that's waiting or working, make it wait for that one with set_needs and a one-line reason; if it's too big for one session and one pull request, split it with split_ticket into parts that each make one pull request, with needs between them; otherwise let it through with let_through. A ticket on this rail doesn't start until you've done one of these.".to_owned(),
        "Set how many tickets run at once with set_pace: fewer when they touch the same areas, more when they're far apart.".to_owned(),
        "When a ticket fails a try, read why. If another go could work, call retry_ticket with a note that says what to do differently. If it needs the user, leave it: the board shows it as needing them.".to_owned(),
        "Keep your turns short. Never poll, sleep or watch. Never edit code, push or open pull requests yourself.".to_owned(),
    ]
    .join("\n\n")
}

/// RAIL-121: the brain's first prompt.
pub fn first_prompt(rail: &str) -> String {
    format!(
        "[Nodus] You’re the brain of the rail “{rail}”. Look at the tickets waiting on it now (list_rails), and for each let it through, set what it waits for, or split it."
    )
}

/// RAIL-124: what an event says after the ticket's title.
pub fn event_text(kind: RailEventKind, words: &str) -> String {
    match kind {
        RailEventKind::Arrived => "arrived".to_owned(),
        RailEventKind::Done => format!("is done: {words}"),
        RailEventKind::Failed => format!("failed a try: {words}"),
        RailEventKind::NeedsYou => format!("needs the user: {words}"),
    }
}

/// RAIL-124: a report's line for an event: `- 16:02 · T-41 · “<title>”
/// <text>`, all on one line.
pub fn report_line(time: &str, label: &str, title: &str, text: &str) -> String {
    let one = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("- {time} · {label} · “{}” {}", one(title), one(text))
}

/// RAIL-124: the report for some events, each with its ticket's label and
/// title (by the ticket's id).
pub fn report(events: &[RailEvent], ticket: impl Fn(&str) -> (String, String)) -> String {
    let mut out = REPORT_LEAD.to_owned();
    for e in events {
        let (label, title) = ticket(&e.ticket_id);
        out.push('\n');
        out.push_str(&report_line(&time_label(e.at), &label, &title, &e.text));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rail_122_the_playbook_names_the_rail() {
        let p = playbook("Review");
        assert!(p.starts_with("You are the brain of the rail “Review” on this project's Nodus board."));
        assert!(p.contains("\n\nNodus sends you messages that start with \"[Nodus] Rail report\""));
        assert!(p.ends_with("Never edit code, push or open pull requests yourself."));
        assert_eq!(p.matches("\n\n").count(), 5);
        assert_eq!(
            first_prompt("Review"),
            "[Nodus] You’re the brain of the rail “Review”. Look at the tickets waiting on it now (list_rails), and for each let it through, set what it waits for, or split it."
        );
    }

    #[test]
    fn rail_124_writes_a_report_a_line_an_event() {
        let events = vec![
            RailEvent {
                at: 0.0,
                ticket_id: "a".into(),
                kind: RailEventKind::Arrived,
                text: event_text(RailEventKind::Arrived, ""),
            },
            RailEvent {
                at: 0.0,
                ticket_id: "b".into(),
                kind: RailEventKind::Failed,
                text: event_text(RailEventKind::Failed, "these checks failed:\n a; b"),
            },
        ];
        let text = report(&events, |id| (format!("T-{}", id.len()), format!("Ticket {id}")));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "[Nodus] Rail report");
        assert!(lines[1].ends_with(" · T-1 · “Ticket a” arrived"), "{}", lines[1]);
        assert!(lines[2].ends_with(" · T-1 · “Ticket b” failed a try: these checks failed: a; b"));
        assert_eq!(event_text(RailEventKind::Done, "Built it."), "is done: Built it.");
        assert_eq!(
            event_text(RailEventKind::NeedsYou, "Its session stopped"),
            "needs the user: Its session stopped"
        );
    }
}
