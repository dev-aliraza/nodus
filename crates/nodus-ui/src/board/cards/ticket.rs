//! A ticket on a rail (spec 23): its chip in the diagram, with the stub,
//! status mark and perforated edge (RAIL-044…RAIL-046), the place a ticket
//! that moved on leaves (RAIL-048), the chip folding to its ID pill and
//! back (RAIL-110), and what its card says when the pointer rests on it
//! (TICKET-020). Lengths are board units ([`fu`]) inside a rail, and screen
//! pixels on the card, which floats over the board.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, ElementId, FontWeight, IntoElement, ParentElement, PathBuilder, PathStyle, Pixels, Rgba,
    Styled, Window, canvas, div, point, px,
};
use lyon::tessellation::StrokeOptions;
use nodus_board::rails::diagram::{CHIP_H, CHIP_W};
use nodus_board::rails::order::{self, Tickets};
use nodus_domain::{BoardRail, BoardTicket, PauseWhy, RailMode, SessionStatus, TicketSourceKind, TicketStatus, label};

use super::Z;
use super::status_dot::status_dot;
use crate::board::units::fu;
use crate::components::icon::{Icon, icon};
use crate::theme::fonts;
use crate::theme::tokens::Tokens;

/// RAIL-044: the stub, and where the perforation runs down it.
pub const STUB_W: f32 = 44.0;
const PERF_FROM: f32 = 6.0;
const PERF_TO: f32 = 38.0;
/// RAIL-110: the ID pill a chip folds down to.
pub const PILL_W: f32 = 40.0;
pub const PILL_H: f32 = 20.0;

/// How long ago, as the card says it (TICKET-020): `just now`, `5m ago`,
/// `2h ago`, `3d ago`.
pub fn ago(now: f64, then: f64) -> String {
    let s = ((now - then) / 1000.0).max(0.0);
    if s < 60.0 {
        "just now".to_owned()
    } else if s < 3600.0 {
        format!("{}m ago", (s / 60.0).floor())
    } else if s < 86_400.0 {
        format!("{}h ago", (s / 3600.0).floor())
    } else {
        format!("{}d ago", (s / 86_400.0).floor())
    }
}

/// TICKET-020: where a ticket came from and how long ago: `From you · 5m
/// ago`, `From a sticky note`, `From “<session title>”`, `From
/// “<rail>”’s brain`, `From T-38` for a copy.
pub fn source_line(
    ticket: &BoardTicket,
    tickets: &Tickets<'_>,
    rail_name: &dyn Fn(&str) -> Option<String>,
    now: f64,
) -> String {
    let from = match ticket.source.kind {
        TicketSourceKind::You => "From you".to_owned(),
        TicketSourceKind::Note => "From a sticky note".to_owned(),
        TicketSourceKind::Session => match ticket.source.title.as_deref().filter(|t| !t.trim().is_empty()) {
            Some(title) => format!("From “{title}”"),
            None => "From a session".to_owned(),
        },
        TicketSourceKind::Rail => {
            let original = ticket.copied_from.as_deref().and_then(|id| tickets.get(id));
            match (original, &ticket.copied_from) {
                (Some(o), _) => format!("From {}", o.label()),
                // A copy whose original was deleted, or a brain's split.
                (None, copied) => {
                    let name = ticket
                        .source
                        .id
                        .as_deref()
                        .and_then(rail_name)
                        .or_else(|| ticket.source.title.clone())
                        .unwrap_or_default();
                    if copied.is_some() {
                        format!("From “{name}”")
                    } else {
                        format!("From “{name}”’s brain")
                    }
                }
            }
        }
    };
    format!("{from} · {}", ago(now, ticket.created_at))
}

/// How a ticket's state line is coloured (TICKET-020).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    /// `Needs you: …`, in the waiting status colour.
    NeedsYou,
}

/// TICKET-020: what a ticket is doing: `Waiting for T-40` (`… and 2
/// more`), `Waiting for the brain`, `Waiting for its turn`, `Working`
/// (`Working · second try`), `Done`, `Needs you: <reason>`, or `Paused at
/// the usage limit`.
pub fn state_line(
    ticket: &BoardTicket,
    rail: Option<&BoardRail>,
    tickets: &Tickets<'_>,
    brain_on_board: bool,
) -> (String, Tone) {
    let limited = rail
        .and_then(|r| r.paused.as_ref())
        .is_some_and(|p| p.why == PauseWhy::Limit);
    match ticket.status {
        TicketStatus::Done => ("Done".to_owned(), Tone::Plain),
        TicketStatus::NeedsYou => match ticket.reason.as_deref().filter(|r| !r.trim().is_empty()) {
            Some(reason) => (format!("Needs you: {reason}"), Tone::NeedsYou),
            None => ("Needs you".to_owned(), Tone::NeedsYou),
        },
        TicketStatus::Working if limited => ("Paused at the usage limit".to_owned(), Tone::Plain),
        TicketStatus::Working if ticket.tries >= 2 => ("Working · second try".to_owned(), Tone::Plain),
        TicketStatus::Working => ("Working".to_owned(), Tone::Plain),
        TicketStatus::Waiting => {
            let unmet = order::unmet_needs(tickets, ticket);
            if let Some(first) = unmet.first() {
                let more = unmet.len() - 1;
                if more == 0 {
                    (format!("Waiting for {}", first.label()), Tone::Plain)
                } else {
                    (format!("Waiting for {} and {more} more", first.label()), Tone::Plain)
                }
            } else if rail.is_some_and(|r| r.mode == RailMode::Brain) && brain_on_board && !ticket.looked {
                ("Waiting for the brain".to_owned(), Tone::Plain)
            } else {
                ("Waiting for its turn".to_owned(), Tone::Plain)
            }
        }
    }
}

/// TICKET-020: `Been through`: the rails it has been done on, then the one
/// it's on, joined by ` → `. None when it has been on no other.
pub fn been_through(ticket: &BoardTicket, rail_name: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let mut names: Vec<String> = ticket.passed.iter().filter_map(|id| rail_name(id)).collect();
    if ticket.passed.last() != Some(&ticket.rail)
        && let Some(here) = rail_name(&ticket.rail)
    {
        names.push(here);
    }
    (names.len() > 1).then(|| names.join(" → "))
}

/// A pull request's chip: `#93`, or the link's last part.
pub fn pr_label(url: &str) -> String {
    let last = url.trim_end_matches('/').rsplit('/').next().unwrap_or(url);
    if !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()) {
        format!("#{last}")
    } else {
        last.to_owned()
    }
}

/// RAIL-048: a place's words: `T-41 → Review`.
pub fn place_text(ticket: &BoardTicket, to: &str) -> String {
    format!("{} → {to}", label(ticket.number))
}

/// RAIL-045: a ticket's status mark: a 7-unit dot, breathing while it
/// works and pulsing while it needs the user, or a 10-unit check once done.
pub fn status_mark(
    id: &str,
    status: TicketStatus,
    z: f32,
    t: &Tokens,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let key = ElementId::Name(format!("ticket-mark-{id}").into());
    match status {
        TicketStatus::Done => icon(Icon::Check, 10.0 * z, 2.5, t.status_done).into_any_element(),
        TicketStatus::Waiting => div()
            .flex_none()
            .size(fu(7.))
            .rounded_full()
            .bg(t.text_tertiary)
            .into_any_element(),
        TicketStatus::Working => status_dot(key, SessionStatus::Working, true, Z(z), window, cx).into_any_element(),
        TicketStatus::NeedsYou => status_dot(key, SessionStatus::Waiting, true, Z(z), window, cx).into_any_element(),
    }
}

/// How a chip is drawn this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChipLook {
    /// RAIL-046: waiting for needs not met yet: 45%.
    pub faded: bool,
    /// RAIL-048: 0…1 through the accent ring after a place was clicked.
    pub ring: Option<f32>,
    /// RAIL-110: 0 a chip, 1 its ID pill, eased.
    pub fold: f32,
    /// TICKET-026: lifted off its rail, with the large shadow.
    pub lifted: bool,
}

/// RAIL-044: a ticket's chip, 124×44, at the top-left of its slot.
pub fn chip(ticket: &BoardTicket, look: ChipLook, z: f32, t: &Tokens, window: &mut Window, cx: &mut App) -> Div {
    let e = look.fold.clamp(0.0, 1.0);
    let lerp = |a: f32, b: f32| a + (b - a) * e;
    let (cw, ch) = (CHIP_W as f32, CHIP_H as f32);
    let (w, h) = (lerp(cw, PILL_W), lerp(ch, PILL_H));
    let mark = status_mark(&ticket.id, ticket.status, z, t, window, cx);
    // The stub's middle, sliding to the pill's as it folds.
    let label_cx = lerp(STUB_W / 2.0, cw / 2.0);
    let label_top = lerp(22.0, (ch - 14.0) / 2.0);
    let rest = (1.0 - 2.0 * e).max(0.0);
    let ring = look.ring.map(|p| {
        let a = 1.0 - crate::theme::motion::ease_out(p);
        div()
            .absolute()
            .left(fu(-3.))
            .top(fu(-3.))
            .w(fu(cw + 6.))
            .h(fu(ch + 6.))
            .rounded(fu(11.))
            .border(fu(2.))
            .border_color(Rgba {
                a: t.accent.a * a,
                ..t.accent
            })
    });
    let perforation = (0..((PERF_TO - PERF_FROM) / 4.0) as usize).map(|i| {
        div()
            .absolute()
            .left(fu(STUB_W))
            .top(fu(PERF_FROM + 4.0 * i as f32))
            .w(fu(1.))
            .h(fu(2.))
            .bg(t.border_strong)
    });
    div()
        .absolute()
        .size(fu(0.))
        .left_0()
        .top_0()
        .when(look.faded, |d| d.opacity(0.45))
        .child(
            div()
                .absolute()
                .left(fu((cw - w) / 2.0))
                .top(fu((ch - h) / 2.0))
                .w(fu(w))
                .h(fu(h))
                .rounded(fu(lerp(8.0, PILL_H / 2.0)))
                .bg(t.bg_elevated)
                .border(fu(1.))
                .border_color(t.border)
                .when(look.lifted, |d| d.shadow(t.lg())),
        )
        .children(ring)
        .when(rest > 0.0, |d| {
            d.child(
                div()
                    .absolute()
                    .left(fu(STUB_W / 2.0 - 5.0))
                    .top(fu(10.))
                    .size(fu(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(rest)
                    .child(mark),
            )
            .children(perforation.map(|p| p.opacity(rest)))
            .child(
                div()
                    .absolute()
                    .left(fu(STUB_W + 8.0))
                    .top_0()
                    .w(fu(cw - STUB_W - 16.0))
                    .h(fu(ch))
                    .flex()
                    .items_center()
                    .opacity(rest)
                    .child(
                        div()
                            .w_full()
                            .text_size(fu(12.))
                            .line_height(fu(16.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.text_primary)
                            .line_clamp(2)
                            .text_ellipsis()
                            .child(ticket.title.clone()),
                    ),
            )
        })
        .child(
            div()
                .absolute()
                .left(fu(label_cx - 22.0))
                .top(fu(label_top))
                .w(fu(44.))
                .h(fu(14.))
                .flex()
                .justify_center()
                .text_size(fu(11.))
                .line_height(fu(14.))
                .font_weight(FontWeight::MEDIUM)
                .font_features(fonts::tabular())
                .text_color(t.text_secondary)
                .whitespace_nowrap()
                .child(ticket.label()),
        )
}

/// The lane's own colour in a chip's box, so arrows passing under a faded
/// chip or a place don't show through it.
pub fn underlay(t: &Tokens) -> Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .w(fu(CHIP_W as f32))
        .h(fu(CHIP_H as f32))
        .rounded(fu(8.))
        .bg(t.bg_canvas)
        .child(div().size_full().rounded(fu(8.)).bg(t.bg_sunken))
}

/// RAIL-048: where a ticket that moved on was: the chip's box, no fill, a
/// dashed edge, `T-41 → Review`.
pub fn place(text: String, opacity: f32, z: f32, t: &Tokens) -> Div {
    let color = t.border_strong;
    div()
        .absolute()
        .left_0()
        .top_0()
        .w(fu(CHIP_W as f32))
        .h(fu(CHIP_H as f32))
        .child(underlay(t))
        .child(
            div()
                .absolute()
                .inset_0()
                .opacity(opacity)
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            let w = f32::from(bounds.size.width);
                            let h = f32::from(bounds.size.height);
                            dashed_rect(bounds.origin, w, h, 8.0 * z, z, (4.0 * z, 3.0 * z), color, window);
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .px(fu(8.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(fu(11.))
                        .line_height(fu(14.))
                        .font_features(fonts::tabular())
                        .text_color(t.text_tertiary)
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(text),
                        ),
                ),
        )
}

/// A dashed rounded rectangle, its dashes `dash` on and off.
#[allow(clippy::too_many_arguments)]
pub fn dashed_rect(
    origin: gpui::Point<Pixels>,
    w: f32,
    h: f32,
    r: f32,
    width: f32,
    dash: (f32, f32),
    color: Rgba,
    window: &mut Window,
) {
    // Inset by half the line so it sits inside the box, as a border does.
    let half = width / 2.0;
    let (x, y, w, h) = (
        f32::from(origin.x) + half,
        f32::from(origin.y) + half,
        w - width,
        h - width,
    );
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let options = StrokeOptions::default().with_line_width(width);
    let mut path = PathBuilder::stroke(px(width))
        .with_style(PathStyle::Stroke(options))
        .dash_array(&[px(dash.0), px(dash.1)]);
    let p = |a: f32, b: f32| point(px(a), px(b));
    let k = 0.5523;
    path.move_to(p(x + r, y));
    path.line_to(p(x + w - r, y));
    path.cubic_bezier_to(p(x + w, y + r), p(x + w - r + k * r, y), p(x + w, y + r - k * r));
    path.line_to(p(x + w, y + h - r));
    path.cubic_bezier_to(
        p(x + w - r, y + h),
        p(x + w, y + h - r + k * r),
        p(x + w - r + k * r, y + h),
    );
    path.line_to(p(x + r, y + h));
    path.cubic_bezier_to(p(x, y + h - r), p(x + r - k * r, y + h), p(x, y + h - r + k * r));
    path.line_to(p(x, y + r));
    path.cubic_bezier_to(p(x + r, y), p(x, y + r - k * r), p(x + r - k * r, y));
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nodus_domain::TicketSource;

    fn ticket(id: &str, number: u32, rail: &str) -> BoardTicket {
        serde_json::from_value(serde_json::json!({
            "id": id, "number": number, "title": format!("Ticket {number}"), "brief": "Do it",
            "source": { "kind": "you" }, "rail": rail, "status": "waiting", "since": 0, "createdAt": 0,
        }))
        .unwrap()
    }

    #[test]
    fn ticket_020_says_how_long_ago() {
        let min = 60_000.0;
        assert_eq!(ago(10_000.0, 0.0), "just now");
        assert_eq!(ago(5.0 * min, 0.0), "5m ago");
        assert_eq!(ago(130.0 * min, 0.0), "2h ago");
        assert_eq!(ago(3.0 * 1440.0 * min + 5.0, 0.0), "3d ago");
        assert_eq!(ago(0.0, 1000.0), "just now", "a clock behind isn't the future");
    }

    #[test]
    fn ticket_020_says_where_it_came_from() {
        let original = ticket("o", 38, "code");
        let copy = BoardTicket {
            source: TicketSource::from(TicketSourceKind::Rail, "code", "Code"),
            copied_from: Some("o".into()),
            created_at: 0.0,
            ..ticket("c", 44, "review")
        };
        let all = [original.clone(), copy.clone()];
        let tickets = Tickets::new(&all);
        let names = |id: &str| (id == "code").then(|| "Code".to_owned());
        let two_hours = 2.0 * 3_600_000.0 + 1.0;
        assert_eq!(source_line(&copy, &tickets, &names, two_hours), "From T-38 · 2h ago");
        assert_eq!(source_line(&original, &tickets, &names, 0.0), "From you · just now");
        let split = BoardTicket {
            copied_from: None,
            ..copy.clone()
        };
        assert_eq!(
            source_line(&split, &tickets, &names, 0.0),
            "From “Code”’s brain · just now"
        );
        let from_session = BoardTicket {
            source: TicketSource::from(TicketSourceKind::Session, "s", "Fix the export"),
            ..ticket("s1", 2, "code")
        };
        assert_eq!(
            source_line(&from_session, &tickets, &names, 0.0),
            "From “Fix the export” · just now"
        );
    }

    #[test]
    fn ticket_020_says_what_it_waits_for() {
        let a = BoardTicket {
            status: TicketStatus::Working,
            ..ticket("a", 40, "code")
        };
        let b = ticket("b", 41, "code");
        let c = ticket("c", 42, "code");
        let d = BoardTicket {
            needs: vec!["a".into(), "b".into(), "c".into()],
            ..ticket("d", 43, "code")
        };
        let all = [a.clone(), b.clone(), c.clone(), d.clone()];
        let tickets = Tickets::new(&all);
        assert_eq!(state_line(&d, None, &tickets, false).0, "Waiting for T-40 and 2 more");
        let one = BoardTicket {
            needs: vec!["a".into()],
            ..d.clone()
        };
        assert_eq!(state_line(&one, None, &tickets, false).0, "Waiting for T-40");
        assert_eq!(state_line(&b, None, &tickets, false).0, "Waiting for its turn");
        assert_eq!(state_line(&a, None, &tickets, false).0, "Working");
        let second = BoardTicket { tries: 2, ..a.clone() };
        assert_eq!(state_line(&second, None, &tickets, false).0, "Working · second try");
        let stuck = BoardTicket {
            status: TicketStatus::NeedsYou,
            reason: Some("Checks failed: the export test".into()),
            ..b.clone()
        };
        assert_eq!(
            state_line(&stuck, None, &tickets, false),
            ("Needs you: Checks failed: the export test".to_owned(), Tone::NeedsYou)
        );
    }

    #[test]
    fn ticket_020_names_the_rails_it_has_been_through() {
        let names = |id: &str| {
            Some(
                match id {
                    "c" => "Code",
                    "r" => "Review",
                    _ => "Release",
                }
                .to_owned(),
            )
        };
        let moved = BoardTicket {
            passed: vec!["c".into(), "r".into()],
            ..ticket("t", 1, "s")
        };
        assert_eq!(been_through(&moved, &names).as_deref(), Some("Code → Review → Release"));
        let done_here = BoardTicket {
            passed: vec!["c".into()],
            ..ticket("t", 1, "c")
        };
        assert_eq!(been_through(&done_here, &names), None);
        assert_eq!(pr_label("https://github.com/o/r/pull/93"), "#93");
    }
}
