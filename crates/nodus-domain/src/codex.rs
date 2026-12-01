//! The model and reasoning level chosen for a Codex turn.

use serde::{Deserialize, Serialize};

use crate::{AppSettings, BoardNode};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodexChoice {
    pub model: Option<String>,
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<crate::SessionPermission>,
}

impl CodexChoice {
    pub fn new(model: Option<&str>, effort: Option<&str>) -> Self {
        let value = |s: &str| (!s.is_empty()).then(|| s.to_owned());
        Self {
            permission: None,
            model: model.and_then(value),
            effort: effort.and_then(value),
        }
    }

    pub fn of_card(node: &BoardNode) -> Self {
        Self {
            permission: node.permission(),
            ..Self::new(node.model(), node.effort())
        }
    }

    pub fn of_settings(settings: &AppSettings) -> Self {
        Self {
            permission: settings.permission_for(crate::SessionProvider::Codex),
            ..Self::new(
                settings.extra.get("codexModel").and_then(serde_json::Value::as_str),
                settings.extra.get("codexEffort").and_then(serde_json::Value::as_str),
            )
        }
    }

    pub fn apply(&self, node: &mut BoardNode) {
        node.set_permission(self.permission);
        for (key, value) in [("model", &self.model), ("effort", &self.effort)] {
            if let Some(value) = value {
                node.extra.insert(key.into(), value.as_str().into());
            } else {
                node.extra.remove(key);
            }
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct CodexModel {
    pub slug: String,
    pub display_name: String,
    pub visibility: String,
    #[serde(default)]
    pub supported_reasoning_levels: Vec<CodexLevel>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CodexLevel {
    pub effort: String,
    #[serde(default)]
    pub description: String,
}
