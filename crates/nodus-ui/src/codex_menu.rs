//! The Codex model picker shared by the board prompt and the chat composer.

use gpui::prelude::*;
use gpui::{AnyElement, App, Entity, MouseButton, div, px};
use nodus_domain::{CodexChoice, CodexModel, SettingsPatch};

use crate::components::icon::{Icon, icon};
use crate::components::tooltip::native_tooltip;
use crate::state::AppState;
use crate::theme::tokens::Tokens;

fn choice(state: &AppState, session: Option<&str>) -> CodexChoice {
    if let Some(id) = session {
        return crate::terminal::actions::card(state, id)
            .map(|c| CodexChoice::of_card(&c.node))
            .unwrap_or_default();
    }
    state
        .settings
        .as_ref()
        .map(CodexChoice::of_settings)
        .unwrap_or_default()
}

pub fn label(state: &AppState, session: Option<&str>) -> String {
    let selected = choice(state, session);
    let model = state
        .codex_models
        .as_deref()
        .unwrap_or_default()
        .iter()
        .find(|m| Some(&m.slug) == selected.model.as_ref());
    let name = model
        .map(|m| m.display_name.as_str())
        .or(selected.model.as_deref())
        .unwrap_or("OpenAI Codex");
    selected
        .effort
        .as_ref()
        .map_or_else(|| name.to_owned(), |e| format!("{name} · {}", effort_label(e)))
}

pub(crate) fn effort_label(effort: &str) -> String {
    match effort {
        "xhigh" => "XHigh".into(),
        "medium" => "Med".into(),
        other => {
            let mut chars = other.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().collect::<String>() + chars.as_str()
            })
        }
    }
}

/// With the CLI default selected, offer levels all visible models accept.
pub(crate) fn levels<'a>(models: &'a [CodexModel], selected: Option<&str>) -> Vec<&'a nodus_domain::CodexLevel> {
    if let Some(slug) = selected {
        return models
            .iter()
            .find(|m| m.slug == slug)
            .into_iter()
            .flat_map(|m| &m.supported_reasoning_levels)
            .collect();
    }
    models
        .first()
        .into_iter()
        .flat_map(|m| &m.supported_reasoning_levels)
        .filter(|l| {
            models
                .iter()
                .all(|m| m.supported_reasoning_levels.iter().any(|e| e.effort == l.effort))
        })
        .collect()
}

pub fn menu(
    state: &Entity<AppState>,
    project: &str,
    session: Option<&str>,
    t: &Tokens,
    scale: f32,
    cx: &App,
) -> AnyElement {
    let s = |n: f32| px(n * scale);
    let current = choice(state.read(cx), session);
    let catalog = state.read(cx).codex_models.as_deref();
    let models = catalog.unwrap_or_default();
    let (pick_state, project, session) = (state.clone(), project.to_owned(), session.map(str::to_owned));
    let save = std::rc::Rc::new(move |next: &CodexChoice, cx: &mut App| {
        pick_state.update(cx, |state, cx| {
            if let Some(id) = &session {
                match state.nodus.sessions().set_codex_choice(&project, id, next) {
                    Ok(()) => {
                        if let Some(mut card) = crate::terminal::actions::card(state, id) {
                            next.apply(&mut card.node);
                            state.upsert_card(card, cx);
                        }
                    }
                    Err(err) => state.show_toast(err.message, cx),
                }
            } else {
                state.update_settings(
                    SettingsPatch {
                        codex_permission: Some(next.permission.map_or("", |p| p.as_str()).to_owned()),
                        codex_model: Some(next.model.clone().unwrap_or_default()),
                        codex_effort: Some(next.effort.clone().unwrap_or_default()),
                        ..Default::default()
                    },
                    cx,
                );
            }
        });
    });
    let pick = |next: CodexChoice| {
        let save = save.clone();
        move |_: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut App| save(&next, cx)
    };
    let for_permission = current.clone();
    let permission_save = save.clone();
    let on_permission: crate::model_menu::OnPermission = std::rc::Rc::new(move |permission, _, cx| {
        permission_save(
            &CodexChoice {
                permission,
                ..for_permission.clone()
            },
            cx,
        )
    });
    let header = |label| {
        div()
            .px(s(8.))
            .py(s(4.))
            .text_size(s(11.))
            .text_color(t.text_tertiary)
            .child(label)
    };
    let rows = std::iter::once(None)
        .chain(models.iter().map(Some))
        .enumerate()
        .map(|(i, model)| {
            let slug = model.map(|m| m.slug.clone());
            let active = slug == current.model;
            let allowed = levels(models, slug.as_deref());
            let next = CodexChoice {
                permission: current.permission,
                model: slug,
                effort: current
                    .effort
                    .clone()
                    .filter(|e| allowed.iter().any(|l| l.effort == *e)),
            };
            div()
                .id(("codex-model", i))
                .flex()
                .items_center()
                .justify_between()
                .flex_none()
                .h(s(30.))
                .px(s(8.))
                .rounded(s(8.))
                .text_size(s(13.))
                .text_color(t.text_primary)
                .hover(|d| d.bg(t.bg_hover))
                .on_click(pick(next))
                .child(model.map_or_else(|| "Default".into(), |m| m.display_name.clone()))
                .when(active, |d| d.child(icon(Icon::Check, 14. * scale, 2., t.text_primary)))
        });
    let efforts = std::iter::once(None)
        .chain(levels(models, current.model.as_deref()).into_iter().map(Some))
        .enumerate()
        .map(|(i, level)| {
            let effort = level.map(|l| l.effort.clone());
            let active = effort == current.effort;
            let next = CodexChoice {
                permission: current.permission,
                model: current.model.clone(),
                effort,
            };
            div()
                .id(("codex-effort", i))
                .h(s(24.))
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .rounded(s(6.))
                .text_size(s(11.))
                .text_color(t.text_secondary)
                .when(active, |d| d.bg(t.bg_elevated).text_color(t.text_primary))
                .hover(|d| d.bg(t.bg_hover))
                .on_click(pick(next))
                .tooltip(native_tooltip(
                    level
                        .map_or("Use the Codex default", |l| l.description.as_str())
                        .to_owned()
                        .into(),
                ))
                .child(level.map_or_else(|| "Auto".into(), |l| effort_label(&l.effort)))
        });
    div()
        .w(s(296.))
        .p(s(6.))
        .flex()
        .flex_col()
        .on_mouse_down(MouseButton::Left, |_, w, cx| {
            w.prevent_default();
            cx.stop_propagation();
        })
        .child(header("Model"))
        .child(
            div()
                .id("codex-model-list")
                .h(s(150.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(rows)
                .when(models.is_empty(), |d| {
                    d.child(
                        div()
                            .px(s(8.))
                            .text_size(s(12.))
                            .text_color(t.text_tertiary)
                            .child(if catalog.is_some() {
                                "Open the Codex CLI to refresh its model list."
                            } else {
                                "Loading Codex models…"
                            }),
                    )
                }),
        )
        .child(div().h(px(1.)).mx(s(8.)).my(s(6.)).bg(t.separator))
        .child(header("Reasoning effort"))
        .child(
            div()
                .m(s(4.))
                .p(s(2.))
                .rounded(s(8.))
                .bg(t.bg_sunken)
                .flex()
                .children(efforts),
        )
        .child(header("Permission"))
        .child(crate::model_menu::permission_buttons(
            t,
            scale,
            nodus_domain::SessionProvider::Codex,
            current.permission,
            &on_permission,
        ))
        .into_any_element()
}
