//! Rails and tickets on the board (spec 23): making and changing rails,
//! putting tickets on them, and keeping their sessions off the board.

#![allow(clippy::needless_pass_by_value)]

mod common;

use common::*;
use nodus_board::geometry::{Point, dock_rect, intersects};
use nodus_board::rails::{MUST_COPY, NewTicket, RailPatch, TicketPatch};
use nodus_domain::{
    BoardRail, BoardTicket, InkColor, LinkEnd, PauseWhy, Rect, SessionStatus, TicketSourceKind, TicketStatus, Transfer,
};
use serde_json::{Map, json};

fn err<T: std::fmt::Debug>(result: Result<T, nodus_board::BoardError>) -> String {
    result.unwrap_err().to_string()
}

fn rail(f: &Fixture) -> BoardRail {
    f.board
        .create_rail("p", Some(Point { x: 3000.0, y: 0.0 }), None)
        .unwrap()
}

fn add(f: &Fixture, rail_id: &str, brief: &str) -> BoardTicket {
    f.board.add_ticket("p", rail_id, &NewTicket::from_you(brief)).unwrap()
}

fn needing(f: &Fixture, rail_id: &str, brief: &str, needs: &[&str]) -> BoardTicket {
    let new = NewTicket {
        needs: needs.iter().map(|n| (*n).to_owned()).collect(),
        ..NewTicket::from_you(brief)
    };
    f.board.add_ticket("p", rail_id, &new).unwrap()
}

fn link(id: &str, from: &str, to: &str) -> nodus_domain::BoardLink {
    nodus_domain::BoardLink {
        id: id.into(),
        from: LinkEnd::on(from),
        to: LinkEnd::on(to),
        color: InkColor::Graphite,
        label: String::new(),
        by: None,
        transfer: None,
        created_at: 0.0,
        style: Default::default(),
        extra: Map::new(),
    }
}

#[tokio::test]
async fn rail_012_a_new_rail_goes_to_a_free_spot_with_the_next_name() {
    let f = Fixture::new();
    f.put(node(A, json!({ "x": 3000, "y": 0, "createdByApp": true })));
    let card = Rect {
        x: 3000.0,
        y: 0.0,
        w: 288.0,
        h: 216.0,
    };
    // RAIL-002
    let first = rail(&f);
    assert_eq!(
        (first.name.as_str(), first.w, first.h, first.pace),
        ("Rail", 286.0, 470.0, 2)
    );
    assert!(!intersects(first.rect(), card, 0.0), "clear of the card: {first:?}");
    let second = rail(&f);
    assert_eq!(second.name, "Rail 2");
    assert!(!intersects(second.rect(), first.rect(), 0.0), "clear of the first rail");
    // From the New menu: its middle at the view's, clear of the dock.
    let dock = f.store.read(|s| dock_rect(s.board("p").unwrap().archive));
    let middle = Point {
        x: dock.x + dock.w / 2.0,
        y: dock.y + dock.h / 2.0,
    };
    let third = f.board.create_rail("p", None, Some(middle)).unwrap();
    assert_eq!(third.name, "Rail 3");
    assert!(!intersects(third.rect(), dock, 0.0));
    // Renamed, a name comes free again.
    f.board
        .change_rail(
            "p",
            &first.id,
            &RailPatch {
                name: Some("Code".into()),
                ..RailPatch::default()
            },
        )
        .unwrap();
    assert_eq!(f.board.create_rail("p", None, None).unwrap().name, "Rail");
    assert!(
        f.events
            .events()
            .contains(&nodus_domain::Event::BoardChanged { project_id: "p".into() })
    );
}

#[tokio::test]
async fn rail_006_changes_a_rail_within_its_bounds() {
    let f = Fixture::new();
    let r = rail(&f);
    let changed = f
        .board
        .change_rail(
            "p",
            &r.id,
            &serde_json::from_value(json!({
                "name": "   ", "x": 10.4, "y": 20.6, "w": 50, "h": 99999, "pace": 3,
                "processor": "session", "job": "  Review the pull request.  ", "paused": true
            }))
            .unwrap(),
        )
        .unwrap();
    assert_eq!(changed.name, "Rail");
    assert_eq!(
        (changed.x, changed.y, changed.w, changed.h),
        (10.0, 21.0, 200.0, 4000.0)
    );
    assert_eq!(changed.pace, 3);
    assert_eq!(changed.processor, nodus_domain::RailProcessor::Session);
    assert_eq!(changed.job.as_deref(), Some("Review the pull request."));
    assert_eq!(changed.paused.as_ref().map(|p| p.why), Some(PauseWhy::You));
    for pace in [0.0, 9.0, 2.5] {
        let patch = RailPatch {
            pace: Some(pace),
            ..RailPatch::default()
        };
        assert_eq!(
            err(f.board.change_rail("p", &r.id, &patch)),
            "The pace is a whole number from 1 to 8"
        );
    }
    let go_on = RailPatch {
        paused: Some(false),
        job: Some(String::new()),
        ..RailPatch::default()
    };
    let changed = f.board.change_rail("p", &r.id, &go_on).unwrap();
    assert!(changed.paused.is_none() && changed.job.is_none());
    assert_eq!(
        err(f.board.change_rail("p", "gone", &RailPatch::default())),
        "That rail is gone"
    );
}

#[tokio::test]
async fn ticket_002_tickets_are_numbered_and_a_number_never_comes_back() {
    let f = Fixture::new();
    let r = rail(&f);
    let one = add(&f, &r.id, "Add the CSV export\n\nOn the orders page.");
    // TICKET-013, TICKET-017
    assert_eq!(
        (one.number, one.title.as_str(), one.brief.as_str()),
        (1, "Add the CSV export", "Add the CSV export\n\nOn the orders page.")
    );
    assert_eq!(
        (one.status, one.since, one.source.kind),
        (TicketStatus::Waiting, NOW, TicketSourceKind::You)
    );
    let two = add(&f, &r.id, "Second");
    f.board.remove_ticket("p", &two.id).unwrap();
    assert_eq!(add(&f, &r.id, "Third").number, 3);
    assert_eq!(f.board_json()["lastTicket"], json!(3));
    // TICKET-023
    let blank = NewTicket {
        title: Some("A title".into()),
        ..NewTicket::from_you("  ")
    };
    assert_eq!(
        err(f.board.add_ticket("p", &r.id, &blank)),
        "Give it a title and a brief"
    );
    assert_eq!(
        err(f.board.add_ticket("p", "gone", &NewTicket::from_you("x"))),
        "That rail is gone"
    );
    assert_eq!(err(f.board.remove_ticket("p", &two.id)), "That ticket is gone");
}

#[tokio::test]
async fn rail_132_tickets_added_together_may_need_each_other() {
    let f = Fixture::new();
    let r = rail(&f);
    let first = NewTicket {
        id: Some("k1".into()),
        title: Some("Orders API".into()),
        done_when: vec![" the API test passes ".into(), String::new()],
        links: vec!["RAIL-132".into(), "RAIL-132".into()],
        ..NewTicket::from_you("Add the orders API.")
    };
    let second = NewTicket {
        needs: vec!["k1".into()],
        ..NewTicket::from_you("Add the export on top.")
    };
    let added = f.board.add_tickets("p", &r.id, &[first, second]).unwrap();
    assert_eq!(added[0].done_when, ["the API test passes"]);
    assert_eq!(added[0].links, ["RAIL-132"]);
    assert_eq!((added[1].needs.clone(), added[1].number), (vec!["k1".to_owned()], 2));
    // A need that isn't there adds nothing at all.
    let bad = [
        NewTicket::from_you("Fine"),
        NewTicket {
            needs: vec!["nope".into()],
            ..NewTicket::from_you("Not fine")
        },
    ];
    assert_eq!(
        err(f.board.add_tickets("p", &r.id, &bad)),
        "There’s no ticket nope on this board"
    );
    assert_eq!(f.board.rails_and_tickets("p").1.len(), 2);
}

#[tokio::test]
async fn ticket_024_a_need_that_makes_a_loop_is_refused() {
    let f = Fixture::new();
    let r = rail(&f);
    let a = add(&f, &r.id, "A");
    let b = needing(&f, &r.id, "B", &[&a.id]);
    let c = needing(&f, &r.id, "C", &[&b.id]);
    let loop_back = TicketPatch {
        needs: Some(vec![c.id.clone()]),
        ..TicketPatch::default()
    };
    assert_eq!(
        err(f.board.change_ticket("p", &a.id, &loop_back)),
        "That would make a loop: T-3 already waits for T-1"
    );
    let itself = TicketPatch {
        needs: Some(vec![a.id.clone()]),
        ..TicketPatch::default()
    };
    assert_eq!(
        err(f.board.change_ticket("p", &a.id, &itself)),
        "A ticket can’t need itself"
    );
    // Other changes go through, trimmed, and a need the brain set goes with it.
    f.store.update(|s| {
        let t = s.board_mut("p").tickets.get_mut(&c.id).unwrap();
        t.brain_needs.insert(b.id.clone(), "same file".into());
    });
    let changed = f
        .board
        .change_ticket(
            "p",
            &c.id,
            &serde_json::from_value(json!({ "title": " Export ", "needs": [a.id], "doneWhen": ["a", " b "] })).unwrap(),
        )
        .unwrap();
    assert_eq!(changed.title, "Export");
    assert_eq!(changed.needs, std::slice::from_ref(&a.id));
    assert!(changed.brain_needs.is_empty());
    assert_eq!(changed.done_when, ["a", "b"]);
    let blank = TicketPatch {
        brief: Some(" ".into()),
        ..TicketPatch::default()
    };
    assert_eq!(
        err(f.board.change_ticket("p", &c.id, &blank)),
        "Give it a title and a brief"
    );
}

#[tokio::test]
async fn ticket_014_sticky_notes_become_tickets_in_the_order_of_their_tops() {
    let f = Fixture::new();
    let r = rail(&f);
    f.store.update(|s| {
        let board = s.board_mut("p");
        for (id, text, x, y) in [
            ("low", "Second\nmore words", 0, 500),
            ("high", "\n  First line  \nthe rest", 300, 100),
            ("empty", "   ", 0, 0),
        ] {
            let note = serde_json::from_value(
                json!({ "id": id, "text": text, "color": "yellow", "x": x, "y": y, "createdAt": 1 }),
            )
            .unwrap();
            board.notes.insert(id.into(), note);
        }
        board.links.insert("l".into(), link("l", "high", "low"));
    });
    let ids = ["low".to_owned(), "high".to_owned(), "empty".to_owned()];
    let made = f.board.notes_to_tickets("p", &r.id, &ids).unwrap();
    let titles: Vec<&str> = made.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["First line", "Second"]);
    assert_eq!(made[0].brief, "First line  \nthe rest");
    assert_eq!(made[0].source.kind, TicketSourceKind::Note);
    let left: Vec<String> = f.store.read(|s| {
        let board = s.board("p").unwrap();
        board.notes.keys().cloned().collect()
    });
    assert_eq!(left, ["empty"], "a note with no words stays");
    assert!(
        f.store.read(|s| s.board("p").unwrap().links.is_empty()),
        "their links went"
    );
}

#[tokio::test]
async fn ticket_025_a_deleted_ticket_archives_its_sessions_and_frees_what_needed_it() {
    let f = Fixture::new();
    let r = rail(&f);
    let a = add(&f, &r.id, "A");
    let b = needing(&f, &r.id, "B", &[&a.id]);
    f.put(node(
        B,
        json!({ "x": 0, "y": 0, "rail": r.id, "ticket": a.id, "createdByApp": true }),
    ));
    f.store.update(|s| {
        let board = s.board_mut("p");
        let t = board.tickets.get_mut(&a.id).unwrap();
        t.sessions = vec![B.into()];
        t.status = TicketStatus::Working;
        board
            .tickets
            .get_mut(&b.id)
            .unwrap()
            .brain_needs
            .insert(a.id.clone(), "x".into());
    });
    f.sessions.set_live(B, SessionStatus::Working);
    f.board.remove_ticket("p", &a.id).unwrap();
    assert!(f.board.ticket("p", &a.id).is_none());
    // RAIL-142: stopped, archived, an ordinary card there.
    let node = f.node(B).unwrap();
    assert!(node.archived && node.rail().is_none() && node.ticket().is_none());
    assert!(f.sessions.log().contains(&format!("stop:{B}")));
    let b = f.board.ticket("p", &b.id).unwrap();
    assert!(b.needs.is_empty() && b.brain_needs.is_empty());
}

#[tokio::test]
async fn rail_032_a_deleted_rail_takes_its_tickets_sessions_and_links() {
    let f = Fixture::new();
    let code = rail(&f);
    let review = rail(&f);
    let t = add(&f, &code.id, "A");
    let elsewhere = add(&f, &review.id, "B");
    f.put(node(C, json!({ "rail": code.id, "createdByApp": true })));
    f.store.update(|s| {
        let board = s.board_mut("p");
        board.rails.get_mut(&code.id).unwrap().brain_id = Some(C.into());
        board.tickets.get_mut(&t.id).unwrap().sessions = vec![D.into()];
    });
    f.put(node(
        D,
        json!({ "rail": code.id, "ticket": t.id, "createdByApp": true }),
    ));
    f.board.save_links("p", &[link("l1", &code.id, &review.id)]);
    assert_eq!(
        f.store
            .read(|s| s.board("p").unwrap().links.get("l1").unwrap().transfer),
        Some(Transfer::Move)
    );
    f.board.remove_rail("p", &code.id).unwrap();
    assert!(f.board.rail("p", &code.id).is_none());
    assert!(f.board.ticket("p", &t.id).is_none());
    assert!(f.board.ticket("p", &elsewhere.id).is_some());
    for id in [C, D] {
        let n = f.node(id).unwrap();
        assert!(n.archived && n.rail().is_none(), "{id}: {n:?}");
    }
    assert!(f.store.read(|s| s.board("p").unwrap().links.is_empty()));
    assert_eq!(err(f.board.remove_rail("p", &code.id)), "That rail is gone");
}

#[tokio::test]
async fn rail_033_clear_finished_takes_the_done_tickets_and_the_places() {
    let f = Fixture::new();
    let code = rail(&f);
    let review = rail(&f);
    let done = add(&f, &code.id, "Done here");
    let moved = add(&f, &code.id, "Moved on");
    let waiting = add(&f, &code.id, "Still waiting");
    f.store.update(|s| {
        let board = s.board_mut("p");
        let d = board.tickets.get_mut(&done.id).unwrap();
        d.status = TicketStatus::Done;
        d.passed = vec![code.id.clone()];
        let m = board.tickets.get_mut(&moved.id).unwrap();
        m.rail = review.id.clone();
        m.passed = vec![code.id.clone()];
    });
    f.board.clear_rail("p", &code.id).unwrap();
    assert!(f.board.ticket("p", &done.id).is_none());
    assert!(f.board.ticket("p", &moved.id).is_some(), "it stays where it is");
    assert!(f.board.ticket("p", &waiting.id).is_some());
    let code = f.board.rail("p", &code.id).unwrap();
    assert_eq!(code.cleared, std::slice::from_ref(&moved.id));
    let tickets = f.board.rails_and_tickets("p").1;
    let layout = nodus_board::rails::diagram::layout(&code, &nodus_board::rails::Tickets::new(&tickets));
    assert_eq!(layout.slots.len(), 1, "only the waiting one is drawn");
}

#[tokio::test]
async fn rail_101_a_link_from_a_rail_to_a_rail_moves_or_copies() {
    let f = Fixture::new();
    let code = rail(&f);
    let review = rail(&f);
    let docs = rail(&f);
    let transfer = |id: &str| {
        f.store
            .read(|s| s.board("p").unwrap().links.get(id).and_then(|l| l.transfer))
    };
    f.board.save_links("p", &[link("l1", &code.id, &review.id)]);
    assert_eq!(transfer("l1"), Some(Transfer::Move));
    // RAIL-102: switched, then saved again as the window has it, it stays.
    f.board.set_transfer("p", "l1", Transfer::Copy).unwrap();
    f.board.save_links("p", &[link("l1", &code.id, &review.id)]);
    assert_eq!(transfer("l1"), Some(Transfer::Copy));
    f.board.set_transfer("p", "l1", Transfer::Move).unwrap();
    // A second rail after Code: both copy, and can't be switched back.
    f.board.save_links("p", &[link("l2", &code.id, &docs.id)]);
    assert_eq!(
        (transfer("l1"), transfer("l2")),
        (Some(Transfer::Copy), Some(Transfer::Copy))
    );
    assert_eq!(err(f.board.set_transfer("p", "l1", Transfer::Move)), MUST_COPY);
    f.board.remove_links("p", &["l2".into()]);
    assert_eq!(transfer("l1"), Some(Transfer::Copy), "the rest stay as they are");
    assert_eq!(
        err(f.board.set_transfer("p", "gone", Transfer::Move)),
        "That link is gone"
    );
    f.put(node(A, json!({ "createdByApp": true })));
    f.board.save_links("p", &[link("l3", &code.id, A)]);
    assert_eq!(transfer("l3"), None);
    assert!(f.board.set_transfer("p", "l3", Transfer::Copy).is_err());
}

#[tokio::test]
async fn rail_140_a_rails_session_is_off_the_board() {
    let f = Fixture::new();
    let r = rail(&f);
    f.talk(A, "Websocket work", "Done", 1);
    f.talk(B, "Websocket ticket", "Done", 2);
    f.put(node(A, json!({ "createdByApp": true })));
    f.put(node(B, json!({ "rail": r.id, "ticket": "t", "createdByApp": true })));
    let drawn: Vec<String> = f.store.read(|s| {
        nodus_board::notes::active_cards(s.board("p").unwrap())
            .map(|n| n.session_id.clone())
            .collect()
    });
    assert_eq!(drawn, [A]);
    let hits = f.board.search("p", "websocket").await.unwrap();
    let ids: Vec<&str> = hits.iter().map(|h| h.session_id.as_str()).collect();
    assert_eq!(ids, [A]);
    // RAIL-020: notes keep clear of the rail.
    let rects = f
        .store
        .read(|s| nodus_board::notes::obstacles(s.board("p").unwrap(), None));
    assert!(rects.contains(&r.rect()));
    assert_eq!(
        f.store
            .read(|s| nodus_board::shapes::item_rect(s.board("p").unwrap(), B)),
        None
    );
    // RAIL-141: nor does it report to a coordinator.
    let coordinator = f
        .store
        .read(|s| nodus_board::coordinator::is_member(s.board("p").unwrap().nodes.get(B).unwrap(), "c"));
    assert!(!coordinator);
    // RAIL-142: archived by the user, it's an ordinary card.
    f.board
        .save_nodes(
            "p",
            &[nodus_domain::NodePatch {
                session_id: B.into(),
                archived: Some(true),
                ..Default::default()
            }],
        )
        .unwrap();
    let node = f.node(B).unwrap();
    assert!(node.archived && !node.off_board());
}

#[tokio::test]
async fn ticket_015_a_dropped_session_becomes_a_ticket() {
    let f = Fixture::new();
    let r = rail(&f);
    f.put(node(A, json!({ "title": "Fix the parser", "createdByApp": true })));
    f.put(node(B, json!({ "kind": "terminal", "createdByApp": true })));
    assert_eq!(
        err(f.board.take_session("p", &r.id, A, "  ", None)),
        "Say what it should do next"
    );
    assert_eq!(
        err(f.board.take_session("p", &r.id, B, "Go", None)),
        "That session can’t go on a rail"
    );
    let t = f
        .board
        .take_session("p", &r.id, A, " Finish the error messages ", None)
        .unwrap();
    assert_eq!(
        (t.title.as_str(), t.brief.as_str()),
        ("Fix the parser", "Finish the error messages")
    );
    assert_eq!(t.step.as_deref(), Some("Finish the error messages"));
    assert_eq!(t.sessions, [A]);
    assert_eq!(
        (t.source.kind, t.source.id.as_deref(), t.source.title.as_deref()),
        (TicketSourceKind::Session, Some(A), Some("Fix the parser"))
    );
    let node = f.node(A).unwrap();
    assert_eq!((node.rail(), node.ticket()), (Some(r.id.clone()), Some(t.id.clone())));
    // Working for a rail already, it can't be dropped again.
    assert!(f.board.take_session("p", &r.id, A, "Again", None).is_err());
    assert_eq!(f.board.ticket_of_session(A).map(|(_, t)| t.id), Some(t.id.clone()));
    assert_eq!(f.board.rail_of_session(A).map(|(_, r)| r.id), Some(r.id.clone()));
}

#[tokio::test]
async fn rail_084_retry_and_mark_done() {
    let f = Fixture::new();
    let r = rail(&f);
    let t = add(&f, &r.id, "Export");
    assert_eq!(
        err(f.board.retry_ticket("p", &t.id, None)),
        "That ticket doesn’t need you"
    );
    // With no session yet, it waits again.
    f.store.update(|s| {
        let ticket = s.board_mut("p").tickets.get_mut(&t.id).unwrap();
        ticket.status = TicketStatus::NeedsYou;
        ticket.reason = Some("Couldn’t start its session: no claude".into());
    });
    assert_eq!(f.board.retry_ticket("p", &t.id, None).unwrap(), None);
    let again = f.board.ticket("p", &t.id).unwrap();
    assert_eq!((again.status, again.reason.clone()), (TicketStatus::Waiting, None));
    // With one, it works there again on one try.
    f.put(node(A, json!({ "rail": r.id, "ticket": t.id, "createdByApp": true })));
    f.store.update(|s| {
        let ticket = s.board_mut("p").tickets.get_mut(&t.id).unwrap();
        ticket.status = TicketStatus::NeedsYou;
        ticket.tries = 2;
        ticket.sessions = vec![A.into()];
        ticket.reason = Some("Checks failed: the export test passes".into());
    });
    let retry = f
        .board
        .retry_ticket("p", &t.id, Some("Use the fixture."))
        .unwrap()
        .unwrap();
    assert_eq!(retry.session_id, A);
    assert_eq!(
        retry.prompt,
        "[Nodus] The user asked you to try T-1 again. Last time: Checks failed: the export test passes. Check each “done when” again, then call finish_ticket.\n\nThe user says: Use the fixture."
    );
    let working = f.board.ticket("p", &t.id).unwrap();
    assert_eq!((working.status, working.tries), (TicketStatus::Working, 1));
    // Mark done: done on its rail, with its card's pull requests, its session stopped.
    f.store.update(|s| {
        let node = s.board_mut("p").nodes.get_mut(A).unwrap();
        node.set_prs(&[nodus_domain::CardPr::found("https://github.com/a/b/pull/7").unwrap()]);
    });
    let done = f.board.mark_done("p", &t.id).unwrap();
    assert_eq!((done.status, done.done_at), (TicketStatus::Done, Some(NOW)));
    assert_eq!(done.passed, std::slice::from_ref(&r.id));
    assert_eq!(done.results.prs, ["https://github.com/a/b/pull/7"]);
    assert!(f.sessions.log().contains(&format!("stop:{A}")));
    assert_eq!(
        f.node(A).unwrap().ticket(),
        Some(t.id.clone()),
        "RAIL-066: its node stays"
    );
}
