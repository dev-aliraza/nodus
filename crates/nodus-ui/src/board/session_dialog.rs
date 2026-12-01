//! Choose a provider before starting a new interactive session.

use gpui::prelude::*;
use gpui::{AnyElement, Context, KeyDownEvent, MouseButton, Window, div, px};

use super::canvas::BoardCanvas;
use crate::components::{button::button, modal::Modal};

pub fn render(canvas: &BoardCanvas, window: &mut Window, cx: &mut Context<'_, BoardCanvas>) -> Option<AnyElement> {
    canvas.new_session?;
    let focus = window.use_keyed_state("new-session-focus", cx, |window, cx| {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        focus
    });
    let close = {
        let board = cx.weak_entity();
        move |_: &mut Window, cx: &mut gpui::App| {
            let _ = board.update(cx, |b, cx| {
                b.new_session = None;
                cx.notify();
            });
        }
    };
    let start = cx.weak_entity();
    let keys = cx.weak_entity();
    let content = div()
        .id("new-session-panel")
        .track_focus(focus.read(cx))
        .p_5()
        .flex()
        .flex_col()
        .gap_4()
        .on_key_down(move |e: &KeyDownEvent, _, cx| {
            match e.keystroke.key.as_str() {
                "escape" => {
                    let _ = keys.update(cx, |b, cx| {
                        b.new_session = None;
                        cx.notify();
                    });
                }
                "enter" => {
                    let _ = keys.update(cx, BoardCanvas::confirm_session);
                }
                _ => return,
            }
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().text_lg().child("New session"))
        .child(crate::provider_picker::defaults(&canvas.state, cx))
        .child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(button("new-session-cancel").ghost().label("Cancel").on_click({
                    let close = close.clone();
                    move |_, w, cx| close(w, cx)
                }))
                .child(
                    button("new-session-start")
                        .primary()
                        .label("Start session")
                        .on_click(move |_, _, cx| {
                            let _ = start.update(cx, BoardCanvas::confirm_session);
                        }),
                ),
        );
    let mut modal = Modal::new("new-session-modal", px(480.), close);
    modal.z = 800;
    Some(modal.render(content, window, cx))
}
