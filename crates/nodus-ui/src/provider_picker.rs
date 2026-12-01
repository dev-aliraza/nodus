//! Provider-specific choices shared by the board's creation dialogs and settings.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Entity, FocusHandle, KeyDownEvent, div, px};
use nodus_domain::{SessionChoice, SessionEffort, SessionModel, SessionProvider};

use crate::components::context_menu::{Menu, MenuItem};
use crate::components::icon::{Icon, icon};
use crate::state::AppState;

pub type OnSelect = Rc<dyn Fn(SessionChoice, &mut App)>;

pub fn current(state: &Entity<AppState>, cx: &App) -> SessionChoice {
    state.read(cx).settings.as_ref().map_or_else(
        || nodus_domain::AppSettings::default().session_choice(),
        nodus_domain::AppSettings::session_choice,
    )
}

pub fn defaults(state: &Entity<AppState>, cx: &App) -> AnyElement {
    controls(state, &current(state, cx), None, None, cx)
}

#[derive(Clone, Copy)]
enum Field {
    Provider,
    Model,
    Effort,
    Permission,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Self::Provider => "Provider",
            Self::Model => "Model",
            Self::Effort => "Effort",
            Self::Permission => "Permission",
        }
    }

    fn options(self, choice: &SessionChoice, state: &AppState) -> Vec<(String, SessionChoice)> {
        let models = state.codex_models.as_deref().unwrap_or_default();
        match self {
            Self::Permission => nodus_domain::SessionPermission::choices(choice.provider)
                .map(|permission| {
                    (
                        permission.map_or("Default", |p| p.label()).into(),
                        SessionChoice {
                            permission,
                            ..choice.clone()
                        },
                    )
                })
                .collect(),
            Self::Provider => {
                let fallback = nodus_domain::AppSettings::default();
                let settings = state.settings.as_ref().unwrap_or(&fallback);
                SessionProvider::ALL
                    .iter()
                    .map(|p| {
                        (
                            p.label().into(),
                            if *p == choice.provider {
                                choice.clone()
                            } else {
                                settings.choice_for(*p)
                            },
                        )
                    })
                    .collect()
            }
            Self::Model => {
                let mut options = vec![("Default".into(), None)];
                match choice.provider {
                    SessionProvider::Claude => options.extend(
                        SessionModel::ALL
                            .iter()
                            .map(|m| (m.label().into(), Some(m.as_str().into()))),
                    ),
                    SessionProvider::Codex => {
                        options.extend(models.iter().map(|m| (m.display_name.clone(), Some(m.slug.clone()))))
                    }
                }
                options
                    .into_iter()
                    .map(|(label, model)| {
                        let mut next = SessionChoice {
                            model,
                            ..choice.clone()
                        };
                        let allowed = Field::Effort.options(&next, state);
                        if !allowed.iter().any(|(_, c)| c.effort == next.effort) {
                            next.effort = None;
                        }
                        (label, next)
                    })
                    .collect()
            }
            Self::Effort => {
                let mut levels = vec![("Auto".into(), None)];
                match choice.provider {
                    SessionProvider::Claude
                        if choice
                            .model
                            .as_deref()
                            .and_then(SessionModel::parse)
                            .is_none_or(|m| m.takes_effort()) =>
                    {
                        levels.extend(
                            SessionEffort::ALL
                                .iter()
                                .map(|e| (e.label().into(), Some(e.as_str().into()))),
                        )
                    }
                    SessionProvider::Codex => levels.extend(
                        crate::codex_menu::levels(models, choice.model.as_deref())
                            .into_iter()
                            .map(|l| (crate::codex_menu::effort_label(&l.effort), Some(l.effort.clone()))),
                    ),
                    SessionProvider::Claude => {}
                }
                levels
                    .into_iter()
                    .map(|(label, effort)| {
                        (
                            label,
                            SessionChoice {
                                effort,
                                ..choice.clone()
                            },
                        )
                    })
                    .collect()
            }
        }
    }

    fn matches(self, a: &SessionChoice, b: &SessionChoice) -> bool {
        match self {
            Self::Provider => a.provider == b.provider,
            Self::Model => a.model == b.model,
            Self::Permission => a.permission == b.permission,
            Self::Effort => a.effort == b.effort,
        }
    }
}

fn select(state: &Entity<AppState>, next: &SessionChoice, on_select: Option<&OnSelect>, cx: &mut App) {
    state.update(cx, |s, cx| {
        s.update_settings(next.settings_patch(), cx);
        if next.provider == SessionProvider::Codex {
            s.load_codex_models(cx);
        }
    });
    if let Some(callback) = on_select {
        callback(next.clone(), cx);
    }
    cx.refresh_windows();
}

pub fn controls(
    state: &Entity<AppState>,
    choice: &SessionChoice,
    on_select: Option<OnSelect>,
    focus: Option<&[FocusHandle; 4]>,
    cx: &App,
) -> AnyElement {
    let t = crate::theme::tokens(cx);
    let control = |index: usize, field: Field| {
        let label = match field {
            Field::Permission => choice.permission.map_or("Default", |p| p.label()).to_owned(),
            Field::Provider => choice.provider.label().to_owned(),
            Field::Model => choice
                .model
                .as_deref()
                .map(|id| match choice.provider {
                    SessionProvider::Claude => SessionModel::parse(id).map_or(id, |m| m.label()).to_owned(),
                    SessionProvider::Codex => state
                        .read(cx)
                        .codex_models
                        .as_deref()
                        .unwrap_or_default()
                        .iter()
                        .find(|m| m.slug == id)
                        .map_or(id, |m| m.display_name.as_str())
                        .to_owned(),
                })
                .unwrap_or_else(|| "Default".into()),
            Field::Effort => choice
                .effort
                .as_deref()
                .map(|effort| match choice.provider {
                    SessionProvider::Claude => SessionEffort::parse(effort).map_or(effort, |e| e.label()).to_owned(),
                    SessionProvider::Codex => crate::codex_menu::effort_label(effort),
                })
                .unwrap_or_else(|| "Auto".into()),
        };
        let state = state.clone();
        let choice = choice.clone();
        let on_select = on_select.clone();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(div().text_xs().text_color(t.text_secondary).child(field.label()))
            .child(
                div()
                    .id(field.label())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(t.separator)
                    .text_sm()
                    .text_color(t.text_primary)
                    .cursor_pointer()
                    .hover(|el| el.bg(t.bg_hover))
                    .focusable()
                    .tab_stop(true)
                    .when_some(focus, |el, stops| el.track_focus(&stops[index]))
                    .focus(|el| el.border_color(t.accent))
                    .on_key_down({
                        let (state, choice, callback) = (state.clone(), choice.clone(), on_select.clone());
                        move |e: &KeyDownEvent, _, cx| {
                            let direction = match e.keystroke.key.as_str() {
                                "left" | "up" => -1,
                                "right" | "down" => 1,
                                _ => return,
                            };
                            let options = field.options(&choice, state.read(cx));
                            let index = options
                                .iter()
                                .position(|(_, next)| field.matches(&choice, next))
                                .unwrap_or(0);
                            let next = index.saturating_add_signed(direction).min(options.len() - 1);
                            select(&state, &options[next].1, callback.as_ref(), cx);
                            cx.stop_propagation();
                        }
                    })
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        let Some(shell) = crate::shell::window::main_shell(cx) else {
                            return;
                        };
                        let menus = shell.read(cx).menus.clone();
                        let mut items = Vec::new();
                        for (label, next) in field.options(&choice, state.read(cx)) {
                            let active = field.matches(&choice, &next);
                            let (state, callback) = (state.clone(), on_select.clone());
                            items.push(MenuItem::Item {
                                label: label.into(),
                                icon: active.then_some(Icon::Check),
                                hint: None,
                                danger: false,
                                disabled: false,
                                on_select: Rc::new(move |_, cx| {
                                    select(&state, &next, callback.as_ref(), cx);
                                }),
                            });
                        }
                        if choice.provider == SessionProvider::Codex
                            && matches!(field, Field::Model | Field::Effort)
                            && state.read(cx).codex_models.as_ref().is_none_or(Vec::is_empty)
                        {
                            state.update(cx, |s, cx| s.load_codex_models(cx));
                            items.push(MenuItem::Item {
                                label: "Codex model catalog unavailable".into(),
                                icon: None,
                                hint: None,
                                danger: false,
                                disabled: true,
                                on_select: Rc::new(|_, _| {}),
                            });
                        }
                        menus.update(cx, |layer, cx| layer.open(Menu::at(window.mouse_position(), items), cx));
                    })
                    .child(div().min_w_0().truncate().child(label))
                    .child(icon(Icon::ChevronDown, 12., 1.5, t.text_secondary)),
            )
    };
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div().flex().gap(px(8.)).children(
                [Field::Provider, Field::Model, Field::Effort]
                    .into_iter()
                    .enumerate()
                    .map(|(i, f)| control(i, f)),
            ),
        )
        .child(control(3, Field::Permission))
        .into_any_element()
}
