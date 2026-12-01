//! A provider and its own model and reasoning effort for a new session.

use crate::{AppSettings, BoardNode, CodexChoice, CreateSessionOptions, SessionKind, SessionProvider, SettingsPatch};
use serde::{Deserialize, Serialize};

string_enum! {
    pub enum SessionPermission {
        Auto = "auto",
        Manual = "default",
        AcceptEdits = "acceptEdits",
        Plan = "plan",
        BypassPermissions = "bypassPermissions",
        Ask = "on-request",
        ApproveForMe = "approve-for-me",
        FullAccess = "full-access",
    }
}

impl SessionPermission {
    pub fn provider(self) -> SessionProvider {
        match self {
            Self::Ask | Self::ApproveForMe | Self::FullAccess => SessionProvider::Codex,
            _ => SessionProvider::Claude,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Manual => "Manual",
            Self::AcceptEdits => "Accept edits",
            Self::Plan => "Plan",
            Self::BypassPermissions => "Bypass permissions",
            Self::Ask => "Ask for approval",
            Self::ApproveForMe => "Approve for me",
            Self::FullAccess => "Full access",
        }
    }

    pub fn choices(provider: SessionProvider) -> impl Iterator<Item = Option<Self>> {
        std::iter::once(None).chain(
            Self::ALL
                .iter()
                .copied()
                .filter(move |p| p.provider() == provider)
                .map(Some),
        )
    }
}

impl BoardNode {
    pub fn permission(&self) -> Option<SessionPermission> {
        let provider = SessionProvider::for_kind(self.kind)?;
        SessionPermission::parse(self.extra.get("permission")?.as_str()?).filter(|p| p.provider() == provider)
    }

    pub fn set_permission(&mut self, permission: Option<SessionPermission>) {
        if let Some(p) = permission.filter(|p| Some(p.provider()) == SessionProvider::for_kind(self.kind)) {
            self.extra.insert("permission".into(), p.as_str().into());
        } else {
            self.extra.remove("permission");
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionChoice {
    pub provider: SessionProvider,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<SessionPermission>,
}

impl AppSettings {
    pub fn permission_for(&self, provider: SessionProvider) -> Option<SessionPermission> {
        let key = match provider {
            SessionProvider::Claude => "claudePermission",
            SessionProvider::Codex => "codexPermission",
        };
        SessionPermission::parse(self.extra.get(key)?.as_str()?).filter(|p| p.provider() == provider)
    }

    pub fn choice_for(&self, provider: SessionProvider) -> SessionChoice {
        let (model, effort) = match provider {
            SessionProvider::Claude => (
                self.session_model().map(|m| m.as_str().to_owned()),
                self.session_effort()
                    .filter(|_| self.session_model().is_none_or(|m| m.takes_effort()))
                    .map(|e| e.as_str().to_owned()),
            ),
            SessionProvider::Codex => {
                let choice = CodexChoice::of_settings(self);
                (choice.model, choice.effort)
            }
        };
        SessionChoice {
            provider,
            permission: self.permission_for(provider),
            model,
            effort,
        }
    }

    pub fn session_choice(&self) -> SessionChoice {
        self.choice_for(self.session_provider())
    }
}

impl SessionChoice {
    /// Fill omitted launch options using only the chosen provider's settings.
    pub fn fill_options(settings: &AppSettings, opts: &mut CreateSessionOptions) {
        if opts.fork.is_some() {
            return;
        }
        let kind = opts.kind.unwrap_or_else(|| settings.session_provider().kind());
        let Some(provider) = SessionProvider::for_kind(Some(kind)) else {
            return;
        };
        let choice = settings.choice_for(provider);
        opts.kind = Some(provider.kind());
        opts.permission = Some(
            opts.permission
                .unwrap_or(choice.permission)
                .filter(|p| p.provider() == provider),
        );
        if opts.model.is_none() {
            opts.model = choice.model;
        }
        if opts.effort.is_none() {
            opts.effort = choice.effort;
        }
        if provider == SessionProvider::Claude && opts.model.as_deref() == Some("haiku") {
            opts.effort = None;
        }
    }

    pub fn of_node(node: &BoardNode) -> Self {
        Self {
            provider: SessionProvider::for_kind(node.kind).unwrap_or(SessionProvider::Claude),
            permission: node.permission(),
            model: node.model().map(str::to_owned),
            effort: node.effort().map(str::to_owned),
        }
    }

    pub fn options(&self) -> CreateSessionOptions {
        CreateSessionOptions {
            kind: Some(self.provider.kind()),
            permission: Some(self.permission),
            model: self.model.clone(),
            effort: self.effort.clone(),
            ..Default::default()
        }
    }

    pub fn apply(&self, node: &mut BoardNode) {
        node.kind = Some(self.provider.kind()).filter(|kind| *kind != SessionKind::Claude);
        match self.provider {
            SessionProvider::Claude => {
                node.set_model(self.model.as_deref().and_then(crate::SessionModel::parse));
                node.set_effort(self.effort.as_deref().and_then(crate::SessionEffort::parse));
                node.set_permission(self.permission);
            }
            SessionProvider::Codex => {
                let choice = CodexChoice {
                    permission: self.permission,
                    ..CodexChoice::new(self.model.as_deref(), self.effort.as_deref())
                };
                choice.apply(node);
            }
        }
    }

    pub fn settings_patch(&self) -> SettingsPatch {
        let model = Some(self.model.clone().unwrap_or_default());
        let effort = Some(self.effort.clone().unwrap_or_default());
        let mut patch = SettingsPatch {
            session_provider: Some(self.provider),
            ..Default::default()
        };
        match self.provider {
            SessionProvider::Claude => {
                patch.claude_permission = Some(self.permission.map_or("", SessionPermission::as_str).to_owned());
                patch.session_model = model;
                patch.session_effort = effort;
            }
            SessionProvider::Codex => {
                patch.codex_permission = Some(self.permission.map_or("", SessionPermission::as_str).to_owned());
                patch.codex_model = model;
                patch.codex_effort = effort;
            }
        }
        patch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remembers_separate_provider_permissions_and_respects_an_explicit_reset() {
        let mut settings = AppSettings::default();
        for p in [SessionPermission::Plan, SessionPermission::FullAccess] {
            let mut choice = settings.choice_for(p.provider());
            choice.permission = Some(p);
            settings.merge_session_choice(&choice.settings_patch());
        }
        assert_eq!(
            settings.permission_for(SessionProvider::Claude),
            Some(SessionPermission::Plan)
        );
        let mut inherit = CreateSessionOptions::default();
        SessionChoice::fill_options(&settings, &mut inherit);
        assert_eq!(inherit.permission, Some(Some(SessionPermission::FullAccess)));
        let mut default = settings.session_choice();
        default.permission = None;
        let mut explicit: CreateSessionOptions =
            serde_json::from_value(serde_json::to_value(default.options()).unwrap()).unwrap();
        SessionChoice::fill_options(&settings, &mut explicit);
        assert_eq!(explicit.permission, Some(None));
        settings.extra.insert("claudePermission".into(), "full-access".into());
        assert_eq!(settings.permission_for(SessionProvider::Claude), None);
    }
}
