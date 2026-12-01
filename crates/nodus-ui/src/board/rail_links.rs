//! An arrow between rails on the board (spec 23): its transfer chip,
//! `moves` or `copies` (RAIL-102), and the tickets riding it as ID pills
//! (RAIL-110…RAIL-112). Both are drawn with the links' labels in the ink
//! layer, placed only along the line `link_line` gives for the link
//! (`routes::at`), so they follow it whatever shape it takes.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, CursorStyle, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TextRun, Window, WindowTextSystem, div, px,
};
use nodus_board::geometry::Point;
use nodus_domain::Rect;

use super::canvas::BoardCanvas;
use super::shapes;
use crate::components::tooltip::native_tooltip;
use crate::theme::tokens::Tokens;
use crate::theme::{fonts, motion};

/// RAIL-102: a transfer chip's words: the UI font, medium, 11 on a line 16
/// tall, 8 units each side and a 1-unit edge.
const CHIP_FONT: f64 = 11.0;
const CHIP_H: f64 = 18.0;
const CHIP_PAD: f64 = 8.0;
/// RAIL-102: how far along its line a chip's middle is, from the start.
const CHIP_ALONG: f64 = 36.0;
/// RAIL-110: the ID pill riding an arrow.
const PILL_W: f64 = 40.0;
const PILL_H: f64 = 20.0;

/// RAIL-102: where an arrow's transfer chip sits: 36 units along its line
/// from the start, or at the middle of a line shorter than 72.
pub(crate) fn chip_point(line: &[Point]) -> Point {
    let total: f64 = line.windows(2).map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y)).sum();
    if total < 2.0 * CHIP_ALONG {
        shapes::at(line, 0.5)
    } else {
        shapes::at(line, CHIP_ALONG / total)
    }
}

/// RAIL-102: what a chip says.
fn transfer_word(transfer: nodus_domain::Transfer) -> &'static str {
    match transfer {
        nodus_domain::Transfer::Move => "moves",
        nodus_domain::Transfer::Copy => "copies",
    }
}

/// A chip's box round its middle, for words `text_w` wide.
fn chip_rect(c: Point, text_w: f64) -> Rect {
    let w = text_w + 2.0 * CHIP_PAD + 2.0;
    Rect {
        x: c.x - w / 2.0,
        y: c.y - CHIP_H / 2.0,
        w,
        h: CHIP_H,
    }
}

/// How wide a chip's words are, in board units.
fn chip_measure(window: &Window) -> impl Fn(&str) -> f64 + use<> {
    let ts: Rc<WindowTextSystem> = window.text_system().clone();
    move |text: &str| {
        let font = gpui::Font {
            weight: FontWeight::MEDIUM,
            ..gpui::font(fonts::UI)
        };
        let run = TextRun {
            len: text.len(),
            font,
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = ts.shape_line(SharedString::from(text.to_owned()), px(CHIP_FONT as f32), &[run], None);
        f64::from(f32::from(shaped.width))
    }
}

impl BoardCanvas {
    /// RAIL-102: the transfer chip at a board point, and whether it can be
    /// switched.
    pub(crate) fn transfer_chip_at(&self, p: Point, window: &Window) -> Option<(String, bool)> {
        let board = self.board.as_ref()?;
        let measure = chip_measure(window);
        board.links.iter().rev().find_map(|l| {
            let transfer = super::rails::transfer_of(board, l)?;
            let line = self.link_line(l)?;
            let r = chip_rect(chip_point(&line), measure(transfer_word(transfer)));
            (p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h)
                .then(|| (l.id.clone(), BoardCanvas::transfer_switchable(board, l)))
        })
    }

    /// RAIL-102: the arrows' transfer chips, drawn with the links' labels.
    pub(crate) fn render_link_transfers(&self, t: &Tokens, window: &mut Window) -> Vec<AnyElement> {
        let Some(board) = self.board.as_ref() else {
            return Vec::new();
        };
        let vp = self.viewport;
        let z = vp.zoom;
        let measure = chip_measure(window);
        let now = std::time::Instant::now();
        board
            .links
            .iter()
            .filter_map(|l| {
                let transfer = super::rails::transfer_of(board, l)?;
                if self.moments.arrival(&l.id, now).is_some() {
                    return None;
                }
                let line = self.link_line(l)?;
                let word = transfer_word(transfer);
                let r = chip_rect(chip_point(&line), measure(word));
                let switchable = BoardCanvas::transfer_switchable(board, l);
                Some(
                    div()
                        .id(gpui::ElementId::Name(format!("transfer-{}", l.id).into()))
                        .absolute()
                        .left(px((vp.x + r.x * z) as f32))
                        .top(px((vp.y + r.y * z) as f32))
                        .w(px((r.w * z) as f32))
                        .h(px((r.h * z) as f32))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px((CHIP_H / 2.0 * z) as f32))
                        .bg(t.bg_elevated)
                        .border(px((1.0 * z).max(0.5) as f32))
                        .border_color(t.border)
                        .font_family(fonts::UI)
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px((CHIP_FONT * z) as f32))
                        .line_height(px((16.0 * z) as f32))
                        .text_color(t.text_secondary)
                        .whitespace_nowrap()
                        .cursor(if switchable {
                            CursorStyle::PointingHand
                        } else {
                            CursorStyle::Arrow
                        })
                        .when(!switchable, |d| {
                            d.tooltip(native_tooltip(nodus_board::rails::MUST_COPY.into()))
                        })
                        .child(word)
                        .into_any_element(),
                )
            })
            .collect()
    }

    /// RAIL-110, RAIL-112: tickets riding their arrows as ID pills, placed
    /// along the line the link is drawn on now.
    pub(crate) fn render_transit_pills(&self, t: &Tokens) -> Vec<AnyElement> {
        let Some(board) = self.board.as_ref() else {
            return Vec::new();
        };
        let vp = self.viewport;
        let z = vp.zoom;
        let now = std::time::Instant::now();
        self.moments
            .transits(now)
            .filter_map(|(transit, leg)| {
                let crate::board::moments::Leg::Ride(p) = leg else {
                    return None;
                };
                let link = board.links.iter().find(|l| l.id == transit.link)?;
                let ticket = board.tickets.iter().find(|tk| tk.id == transit.ticket)?;
                let line = self.link_line(link)?;
                let c = shapes::at(&line, f64::from(motion::ease_in_out(p)));
                Some(
                    div()
                        .absolute()
                        .left(px((vp.x + (c.x - PILL_W / 2.0) * z) as f32))
                        .top(px((vp.y + (c.y - PILL_H / 2.0) * z) as f32))
                        .w(px((PILL_W * z) as f32))
                        .h(px((PILL_H * z) as f32))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px((PILL_H / 2.0 * z) as f32))
                        .bg(t.bg_elevated)
                        .border(px((1.0 * z).max(0.5) as f32))
                        .border_color(t.border)
                        .shadow(t.sm())
                        .font_family(fonts::UI)
                        .font_weight(FontWeight::MEDIUM)
                        .font_features(fonts::tabular())
                        .text_size(px((11.0 * z) as f32))
                        .line_height(px((14.0 * z) as f32))
                        .text_color(t.text_secondary)
                        .whitespace_nowrap()
                        .child(ticket.label())
                        .into_any_element(),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rail_102_the_chip_sits_36_along_the_line() {
        let l_shape = [
            Point { x: 0.0, y: 0.0 },
            Point { x: 20.0, y: 0.0 },
            Point { x: 20.0, y: 100.0 },
        ];
        assert_eq!(chip_point(&l_shape), Point { x: 20.0, y: 16.0 });
        let short = [Point { x: 0.0, y: 0.0 }, Point { x: 50.0, y: 0.0 }];
        assert_eq!(chip_point(&short), Point { x: 25.0, y: 0.0 });
    }
}
