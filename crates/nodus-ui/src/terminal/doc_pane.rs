//! A doc's pane in the session window (spec 24, DOC-035, DOC-036): the
//! window as MODAL describes it, with a doc's own header (its `FileText`,
//! title and path, the save state, `M↓`, then the pane's buttons), and the
//! doc's editor with its message line under it, the text's column centred.
//! Esc never closes the window (MODAL-003).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, SharedString, Styled, Subscription, Window, div, px, relative,
};

use super::panes::doc_pane;
use super::session_window::pane_buttons;
use crate::board::cards::doc::{SHOW_MARKDOWN, bar_button, markdown_mark};
use crate::components::icon::{Icon, icon};
use crate::doc_editor;
use crate::doc_editor::editor::DocEditor;
use crate::platform::Platform;
use crate::state::AppState;
use crate::theme::tokens::*;
use crate::theme::{self, fonts};

/// SPLIT-008: how far a pane the keyboard isn't in fades toward its background.
const UNFOCUSED_VEIL: f32 = 0.3;

/// DOC-036: the window's close button's tooltip while it shows the doc alone.
pub fn close_tooltip(platform: Platform) -> String {
    let keys = if platform.is_mac() { "⌘W" } else { "Ctrl+Shift+W" };
    format!("Close ({keys}). The doc stays open on the board.")
}

/// The session window's pane for one doc.
pub struct DocPane {
    state: Entity<AppState>,
    pub doc_id: String,
    /// The pane's id among the window's (`doc:<id>`).
    pub pane_id: String,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl DocPane {
    pub fn new(
        state: Entity<AppState>,
        doc_id: String,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let handle = cx.focus_handle();
        // MODAL-007: the pane opened in front takes the keyboard, which its
        // editor takes from it once drawn.
        if focus {
            window.focus(&handle, cx);
        }
        let subscriptions = vec![
            cx.observe(&state, |_, _, cx| cx.notify()),
            // DOC-051: its pane closing writes a pending save.
            cx.on_release(|pane, cx| doc_editor::flush(&pane.doc_id, cx)),
        ];
        Self {
            pane_id: doc_pane(&doc_id),
            doc_id,
            focus: handle,
            _subscriptions: subscriptions,
            state,
        }
    }

    /// SPLIT-008: another pane has the keyboard.
    fn unfocused(&self, cx: &App) -> bool {
        let panes = &self.state.read(cx).session_window;
        panes.len() > 1 && panes.focused() != Some(self.pane_id.as_str())
    }

    /// Which of the window's rounded corners this pane has.
    fn outer_corners(&self, cx: &App) -> [bool; 4] {
        let panes = &self.state.read(cx).session_window;
        let index = panes.ids().iter().position(|id| *id == self.pane_id).unwrap_or(0);
        super::panes::outer_corners(panes.len().max(1), index)
    }

    /// DOC-036: `FileText`, the title (MODAL-014's place and type) with the
    /// path under it, the save state, `M↓`, then the pane's buttons.
    fn header(
        &self,
        title: String,
        path: &str,
        editor: &Entity<DocEditor>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let t = theme::tokens(cx);
        let focused = !self.unfocused(cx);
        let rounded = self.outer_corners(cx);
        let raw = doc_editor::shows_raw(&self.doc_id, cx);
        let md = self.doc_id.clone();
        let heading = div()
            .flex()
            .flex_col()
            .justify_center()
            .min_w_0()
            .flex_1()
            .child(
                div()
                    .font_family(fonts::DISPLAY)
                    .text_size(TEXT_MD)
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(!focused, |d| d.text_color(t.text_secondary))
                    .truncate()
                    .child(SharedString::from(title)),
            )
            .child(
                div()
                    .mt(px(1.))
                    .font_family(fonts::mono())
                    .text_size(TEXT_XS)
                    .line_height(relative(1.4))
                    .text_color(t.text_tertiary)
                    .truncate()
                    .child(SharedString::from(path.to_owned())),
            );
        let actions = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .flex_none()
            .children(doc_editor::save_state(Some(editor), &t, cx).map(|s| div().mr(px(4.)).child(s)))
            .child(bar_button(
                "doc-pane-md".into(),
                SHOW_MARKDOWN,
                raw,
                &t,
                markdown_mark,
                move |_, cx| doc_editor::toggle_raw(&md, cx),
            ))
            .children(pane_buttons(
                &self.state,
                &self.pane_id,
                close_tooltip(Platform::CURRENT),
                window,
                cx,
            ));
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .flex_none()
            .h(px(48.))
            .pl(px(16.))
            .pr(px(10.))
            .bg(t.bg_elevated)
            // The panel clips square, so the window's corners are rounded here.
            .when(rounded[0], |d| d.rounded_tl(RADIUS_XL))
            .when(rounded[1], |d| d.rounded_tr(RADIUS_XL))
            .border_b(px(0.5))
            .border_color(t.separator)
            .child(icon(Icon::FileText, 14., 2., t.text_secondary))
            .child(heading)
            .child(actions)
            .into_any_element()
    }
}

impl Render for DocPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
        let (doc, read, message) = {
            let s = self.state.read(cx);
            let board = s.board.as_ref();
            let doc = board.and_then(|b| b.docs.iter().find(|d| d.id == self.doc_id)).cloned();
            let read = s.docs.read.get(&self.doc_id).cloned();
            let message = doc.as_ref().and_then(|d| {
                let title = |id: &str| {
                    board?
                        .cards
                        .iter()
                        .find(|c| c.node.session_id == id)
                        .map(crate::board::layout::card_title)
                };
                crate::board::docs::change_message(
                    &d.path,
                    s.docs.changes.get(&self.doc_id),
                    crate::parity::now_ms(cx),
                    title,
                )
            });
            (doc, read, message)
        };
        let Some(doc) = doc else {
            return div().id("doc-pane-gone").size_full().into_any_element();
        };
        let title = read
            .as_ref()
            .map_or_else(|| nodus_domain::file_stem(&doc.path), |r| r.face.title.clone());
        // DOC-036: the editor, the board's open doc's own.
        let Some(project_id) = self.state.read(cx).board.as_ref().map(|b| b.project.id.clone()) else {
            return div().id("doc-pane-gone").size_full().into_any_element();
        };
        let editor = doc_editor::editor(&self.doc_id, &project_id, &doc.path, &self.state, cx);
        let remove: doc_editor::OnRemove = {
            let (state, id) = (self.state.clone(), self.doc_id.clone());
            std::rc::Rc::new(move |_, cx| state.update(cx, |s, cx| s.remove_docs(vec![id.clone()], cx)))
        };
        editor.update(cx, |e, _| {
            e.on_remove = Some(remove);
            e.editable = true;
        });
        // The pane's keyboard is its editor's.
        if self.focus.is_focused(window) {
            let handle = editor.read(cx).focus.clone();
            window.focus(&handle, cx);
        }
        let header = self.header(title, &doc.path, &editor, window, cx);
        let message = editor.read(cx).message().or(message);
        let rounded = self.outer_corners(cx);
        let dim = self.unfocused(cx);
        let focus = self.focus.clone();
        let body = div()
            .id("doc-pane-body")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .bg(t.bg_elevated)
            .when(rounded[3], |d| d.rounded_bl(RADIUS_XL))
            .when(rounded[2], |d| d.rounded_br(RADIUS_XL))
            // MODAL-008: a press in the body gives the pane the keyboard.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&focus, cx))
            .child(div().flex_1().min_h_0().child(editor))
            .child(doc_editor::message_line(message.as_deref(), &t))
            .when(dim, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(gpui::Rgba {
                            a: UNFOCUSED_VEIL,
                            ..t.bg_elevated
                        })
                        .when(rounded[3], |d| d.rounded_bl(RADIUS_XL))
                        .when(rounded[2], |d| d.rounded_br(RADIUS_XL)),
                )
            });
        div()
            .id(SharedString::from(format!("doc-pane-{}", self.doc_id)))
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .line_height(relative(1.4))
            .child(header)
            .child(body)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_036_the_window_on_a_doc_alone_says_what_closing_it_does() {
        assert_eq!(
            close_tooltip(Platform::Mac),
            "Close (⌘W). The doc stays open on the board."
        );
        assert_eq!(
            close_tooltip(Platform::Windows),
            "Close (Ctrl+Shift+W). The doc stays open on the board."
        );
    }
}
