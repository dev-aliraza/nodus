//! Dragging a ticket to another rail (spec 23, TICKET-026…TICKET-028): its
//! chip pressed and lifted, following the pointer over the board, the rail
//! under it lit (RAIL-034), and let go: moved there (`rails:move-ticket`),
//! or back to its place with the board's glide. A working ticket only gives
//! a little, and says why it can't go.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, IntoElement, MouseDownEvent, ParentElement, Pixels, Point as GPoint, Styled, Window, div, px,
};
use nodus_board::geometry::Point;
use nodus_board::rails::diagram::{CHIP_H, CHIP_W};
use nodus_board::rails::{STILL_WORKING, outputs};
use nodus_domain::{BoardTicket, Rect, TicketStatus};

use super::canvas::{BoardCanvas, Gesture};
use super::cards::ticket::{self, ChipLook};
use super::scene::NodeKind;
use super::units::zoomed;
use crate::theme::{self, fonts, motion};

/// TICKET-028: how far a working ticket gives as it's pulled, at most, in
/// board units, and over how long a pull it gets there.
const HELD_GIVE: f64 = 14.0;
const HELD_PULL: f64 = 80.0;
/// TICKET-028: how long its hint stays once it's let go.
const HINT_MS: u64 = 1500;
/// TICKET-027, TICKET-028: the board's glide (a note's, a tile's).
const SETTLE_MS: u64 = 420;
/// TICKET-026: a lifted chip's own place shows it at this.
pub const GHOST: f32 = 0.3;

/// A chip gliding into its place once it's let go: back where it was, or
/// into the rail it moved to (wherever that place is drawn now).
#[derive(Debug, Clone)]
pub(crate) struct Settle {
    pub ticket: String,
    /// Going back to where it was lifted from: its place shows it as it
    /// did while it was lifted, until it's there.
    pub back: bool,
    pub from: Rect,
    pub start: Instant,
    pub duration: Duration,
}

impl Settle {
    /// How far it has come, 0…1, eased; None once it's there.
    fn progress(&self, now: Instant) -> Option<f32> {
        let t = now.saturating_duration_since(self.start).as_secs_f32() / self.duration.as_secs_f32().max(1e-6);
        (t < 1.0).then(|| motion::ease_out(t))
    }
}

/// TICKET-028: the hint under a working ticket that was dragged: shown
/// while it's held, and until `until` once it's let go.
#[derive(Debug, Clone)]
pub(crate) struct HeldHint {
    pub ticket: String,
    pub until: Option<Instant>,
}

/// TICKET-028: how far a working ticket gives when the pointer has gone
/// (`dx`, `dy`) board units from where it was pressed: a little, ever
/// less, never more than [`HELD_GIVE`].
pub fn held_give(dx: f64, dy: f64) -> (f64, f64) {
    let d = dx.hypot(dy);
    if d < 1e-9 {
        return (0.0, 0.0);
    }
    let give = HELD_GIVE * (1.0 - (-d / HELD_PULL).exp());
    (dx / d * give, dy / d * give)
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    let t = f64::from(t);
    let mix = |x: f64, y: f64| x + (y - x) * t;
    Rect {
        x: mix(a.x, b.x),
        y: mix(a.y, b.y),
        w: mix(a.w, b.w),
        h: mix(a.h, b.h),
    }
}

impl BoardCanvas {
    /// TICKET-021, TICKET-026: a press on a ticket's chip: a click, or a
    /// drag once it moves.
    pub(crate) fn press_ticket(
        &mut self,
        id: &str,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(chip) = self.ticket_box(id) else { return };
        window.focus(&self.focus, cx);
        let p = self.to_flow(e.position);
        self.pointer = Some(e.position);
        self.gesture = Gesture::TicketPress {
            ticket: id.to_owned(),
            start: e.position,
            grab: Point {
                x: p.x - chip.x,
                y: p.y - chip.y,
            },
            lift: !self.read_only(),
        };
    }

    /// The ticket lifted now, if any.
    pub(crate) fn lifted_ticket(&self) -> Option<&str> {
        match &self.gesture {
            Gesture::TicketDrag { ticket, .. } => Some(ticket),
            _ => None,
        }
    }

    /// A chip gliding into its place after it was let go: whether it's
    /// going back to where it was.
    pub(crate) fn settling(&self, ticket: &str, now: Instant) -> Option<bool> {
        self.rails
            .settle
            .as_ref()
            .filter(|s| s.ticket == ticket && s.progress(now).is_some())
            .map(|s| s.back)
    }

    /// Where a lifted chip is, in board units: under the pointer where it
    /// was grabbed, or, working, given a little from its place.
    fn lifted_box(&self, ticket: &str, start: GPoint<Pixels>, grab: Point, pointer: GPoint<Pixels>) -> Option<Rect> {
        let working = self.ticket(ticket)?.status == TicketStatus::Working;
        if working {
            let home = self.ticket_box(ticket)?;
            let zoom = self.viewport.zoom.max(0.01);
            let dx = f64::from(f32::from(pointer.x - start.x)) / zoom;
            let dy = f64::from(f32::from(pointer.y - start.y)) / zoom;
            let (gx, gy) = held_give(dx, dy);
            return Some(Rect {
                x: home.x + gx,
                y: home.y + gy,
                ..home
            });
        }
        let p = self.to_flow(pointer);
        Some(Rect {
            x: p.x - grab.x,
            y: p.y - grab.y,
            w: CHIP_W,
            h: CHIP_H,
        })
    }

    /// TICKET-026: the rail a lifted chip's centre is over, if it's not the
    /// ticket's own: the topmost thing there, so a card over a rail isn't it.
    fn rail_for_ticket(&self, ticket: &BoardTicket, chip: Rect) -> Option<String> {
        let c = Point {
            x: chip.x + chip.w / 2.0,
            y: chip.y + chip.h / 2.0,
        };
        let top = super::scene::paint_order(&self.nodes)
            .into_iter()
            .rev()
            .map(|i| &self.nodes[i])
            .filter(|n| !n.hidden)
            .find(|n| super::layout::contains_point(n.rect(), c))?;
        (matches!(top.kind, NodeKind::Rail { .. }) && top.id != ticket.rail).then(|| top.id.clone())
    }

    /// The pointer moved while a chip is pressed or lifted.
    pub(crate) fn ticket_pointer_move(&mut self, at: GPoint<Pixels>, cx: &mut Context<'_, Self>) {
        let (ticket, start, grab) = match self.gesture.clone() {
            Gesture::TicketPress {
                ticket,
                start,
                grab,
                lift,
            } => {
                // BOARD-186: within 4px it's still a click.
                if !lift || super::input::distance(start, at) <= super::input::DRAG_THRESHOLD {
                    return;
                }
                self.close_menu(cx);
                self.rails.hover = None;
                if self.ticket(&ticket).is_some_and(|t| t.status == TicketStatus::Working) {
                    self.rails.held_hint = Some(HeldHint {
                        ticket: ticket.clone(),
                        until: None,
                    });
                    self.rails.hint_timer = None;
                }
                (ticket, start, grab)
            }
            Gesture::TicketDrag {
                ticket, start, grab, ..
            } => (ticket, start, grab),
            _ => return,
        };
        self.gesture = Gesture::TicketDrag {
            ticket: ticket.clone(),
            start,
            grab,
            pointer: at,
        };
        self.ticket_hot(cx);
        cx.notify();
    }

    /// RAIL-034: the rail a lifted chip would land on lights up; none for a
    /// working one (TICKET-028).
    pub(crate) fn ticket_hot(&mut self, cx: &mut Context<'_, Self>) {
        let Gesture::TicketDrag {
            ticket,
            start,
            grab,
            pointer,
        } = &self.gesture
        else {
            return;
        };
        let hot = self.ticket(ticket).cloned().and_then(|tk| {
            if tk.status == TicketStatus::Working {
                return None;
            }
            let chip = self.lifted_box(&tk.id, *start, *grab, *pointer)?;
            self.rail_for_ticket(&tk, chip)
        });
        if self.rails.hot != hot {
            self.rails.hot = hot;
            cx.notify();
        }
    }

    /// Let go: a click on a chip that didn't move (TICKET-021); a lifted
    /// one moves to the rail under it (TICKET-027) or goes back (TICKET-028).
    pub(crate) fn ticket_pointer_up(&mut self, gesture: Gesture, cx: &mut Context<'_, Self>) {
        match gesture {
            Gesture::TicketPress { ticket, .. } => self.open_ticket(&ticket, cx),
            Gesture::TicketDrag {
                ticket,
                start,
                grab,
                pointer,
            } => self.drop_ticket(&ticket, start, grab, pointer, cx),
            _ => {}
        }
    }

    fn drop_ticket(
        &mut self,
        id: &str,
        start: GPoint<Pixels>,
        grab: Point,
        pointer: GPoint<Pixels>,
        cx: &mut Context<'_, Self>,
    ) {
        self.rails.hot = None;
        let Some(ticket) = self.ticket(id).cloned() else {
            cx.notify();
            return;
        };
        let Some(from) = self.lifted_box(id, start, grab, pointer) else {
            return;
        };
        let working = ticket.status == TicketStatus::Working;
        if working {
            self.rails.held_hint = Some(HeldHint {
                ticket: id.to_owned(),
                until: Some(Instant::now() + Duration::from_millis(HINT_MS)),
            });
            self.rails.hint_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(HINT_MS + 20))
                    .await;
                let _ = this.update(cx, |c, cx| {
                    c.rails.held_hint = None;
                    cx.notify();
                });
            }));
        }
        let to = (!working).then(|| self.rail_for_ticket(&ticket, from)).flatten();
        if let Some(rail) = &to {
            self.move_ticket_to(&ticket, rail, cx);
        }
        self.rails.settle = Some(Settle {
            ticket: id.to_owned(),
            back: to.is_none(),
            from,
            start: Instant::now(),
            duration: motion::duration(cx, Duration::from_millis(SETTLE_MS)),
        });
        cx.notify();
    }

    /// TICKET-027: the ticket on another rail, here at once and then in the
    /// core; a failure says why and the board as the core has it comes back.
    fn move_ticket_to(&mut self, ticket: &BoardTicket, rail: &str, cx: &mut Context<'_, Self>) {
        let now = crate::parity::now_ms(cx);
        self.moments.carried(&ticket.id, rail);
        let to = rail.to_owned();
        self.patch_ticket_here(&ticket.id, move |t| outputs::moved_on(t, &to, now), cx);
        let (nodus, rt) = (self.nodus(cx), crate::board::core_rt(cx));
        let (project_id, id, to, back) = (
            self.project_id.clone(),
            ticket.id.clone(),
            rail.to_owned(),
            ticket.rail.clone(),
        );
        cx.spawn(async move |this, cx| {
            let pid = project_id.clone();
            let ticket_id = id.clone();
            let done = crate::board::on_core(
                &rt,
                async move { nodus.rails().move_ticket(&pid, &ticket_id, &to).await },
            )
            .await;
            if let Err(err) = done {
                let _ = this.update(cx, |c, cx| {
                    c.show_toast(err.ipc_message(), cx);
                    c.moments.carried(&id, &back);
                    c.state.update(cx, |s, cx| s.load_board(&project_id, cx));
                });
            }
        })
        .detach();
    }

    /// TICKET-026…TICKET-028: the lifted chip over the board, or the one
    /// gliding into its place, and the hint under a working one.
    pub(crate) fn render_lifted_ticket(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> Vec<AnyElement> {
        let now = Instant::now();
        let lifted = match &self.gesture {
            Gesture::TicketDrag {
                ticket,
                start,
                grab,
                pointer,
            } => self
                .lifted_box(ticket, *start, *grab, *pointer)
                .map(|r| (ticket.clone(), r, true)),
            _ => None,
        };
        let drawn = lifted.or_else(|| {
            let settle = self.rails.settle.clone()?;
            let Some(p) = settle.progress(now) else {
                self.rails.settle = None;
                return None;
            };
            let home = self.ticket_box(&settle.ticket)?;
            window.request_animation_frame();
            Some((settle.ticket, lerp_rect(settle.from, home, p), false))
        });
        let t = theme::tokens(cx);
        let vp = self.viewport;
        let z = vp.zoom as f32;
        let mut out: Vec<AnyElement> = Vec::new();
        if let Some((id, r, lifted)) = &drawn
            && let Some(tk) = self.ticket(id).cloned()
        {
            let look = ChipLook {
                lifted: *lifted || self.rails.settle.is_some(),
                ..ChipLook::default()
            };
            let chip = ticket::chip(&tk, look, z, &t, window, cx);
            out.push(
                div()
                    .absolute()
                    .left(px((vp.x + r.x * vp.zoom) as f32))
                    .top(px((vp.y + r.y * vp.zoom) as f32))
                    .w(px((r.w * vp.zoom) as f32))
                    .h(px((r.h * vp.zoom) as f32))
                    .font_family(fonts::UI)
                    .child(zoomed(z, div().relative().size_full().child(chip)))
                    .into_any_element(),
            );
        }
        // TICKET-028: under the chip, wherever it's drawn.
        let hint = self
            .rails
            .held_hint
            .clone()
            .filter(|h| h.until.is_none_or(|until| now < until));
        if let Some(hint) = hint {
            let r = drawn
                .as_ref()
                .filter(|(id, ..)| id == &hint.ticket)
                .map(|(_, r, _)| *r)
                .or_else(|| self.ticket_box(&hint.ticket));
            if let Some(r) = r {
                let (cx_, below) = (vp.x + (r.x + r.w / 2.0) * vp.zoom, vp.y + (r.y + r.h) * vp.zoom + 6.0);
                out.push(
                    div()
                        .absolute()
                        .left(px((cx_ - 160.0) as f32))
                        .top(px(below as f32))
                        .w(px(320.))
                        .flex()
                        .justify_center()
                        .child(crate::components::tooltip::bubble(t.dark, STILL_WORKING))
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// A ticket changed here at once, before the core has it: in what the
    /// board draws, and in the store's board it follows.
    fn patch_ticket_here(&mut self, id: &str, f: impl Fn(&mut BoardTicket), cx: &mut Context<'_, Self>) {
        for board in [self.board.as_mut(), self.source.as_mut()].into_iter().flatten() {
            if let Some(t) = board.tickets.iter_mut().find(|t| t.id == id) {
                f(t);
            }
        }
        self.rebuild(cx);
        self.state.update(cx, |s, cx| {
            if let Some(t) = s.board.as_mut().and_then(|b| b.tickets.iter_mut().find(|t| t.id == id)) {
                f(t);
                cx.notify();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_028_a_working_ticket_gives_only_a_little() {
        assert_eq!(held_give(0.0, 0.0), (0.0, 0.0));
        let (x, y) = held_give(30.0, 0.0);
        assert!(x > 0.0 && x < 30.0 && y == 0.0, "{x}");
        let (far, _) = held_give(10_000.0, 0.0);
        assert!(far <= HELD_GIVE && far > HELD_GIVE - 0.01);
        let (x, y) = held_give(-300.0, 400.0);
        assert!(x < 0.0 && y > 0.0 && x.hypot(y) < HELD_GIVE);
        // Pulled further, it gives more, never less.
        assert!(held_give(60.0, 0.0).0 > held_give(30.0, 0.0).0);
    }

    #[test]
    fn ticket_027_a_settling_chip_eases_into_its_place() {
        let now = Instant::now();
        let s = Settle {
            ticket: "t".into(),
            back: true,
            from: Rect {
                x: 0.0,
                y: 0.0,
                w: CHIP_W,
                h: CHIP_H,
            },
            start: now,
            duration: Duration::from_millis(SETTLE_MS),
        };
        assert_eq!(s.progress(now), Some(0.0));
        let half = s.progress(now + Duration::from_millis(SETTLE_MS / 2)).unwrap();
        assert!(half > 0.5, "ease out: past halfway at half the time ({half})");
        assert_eq!(s.progress(now + Duration::from_millis(SETTLE_MS)), None);
        let to = Rect {
            x: 100.0,
            y: 50.0,
            w: CHIP_W,
            h: CHIP_H,
        };
        assert_eq!(lerp_rect(s.from, to, 1.0), to);
    }
}
