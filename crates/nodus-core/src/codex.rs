//! Start the local Codex adapter in the session host, using this desktop binary.

use nodus_platform::env::EnvMap;
use nodus_sessions::launch;
use std::path::PathBuf;

pub(crate) fn command(
    executable: PathBuf,
    directory: Option<PathBuf>,
    opts: &launch::SpawnOptions,
    mut env: EnvMap,
    hook_env: EnvMap,
    relays_mcp: bool,
) -> Result<launch::Command, String> {
    if !executable.is_file() {
        return Err("Could not locate the Nodus executable. Restart Nodus to launch a Codex session.".into());
    }
    let dir = directory.ok_or("Invalid Codex card id")?;
    let cli = nodus_platform::env::require_codex(&env)?;
    let mut args = vec![
        "codex-session".to_owned(),
        dir.to_string_lossy().into_owned(),
        cli.file.to_string_lossy().into_owned(),
    ];
    args.extend(cli.args);
    args.extend(["-c".into(), "sandbox_workspace_write.network_access=true".into()]);

    env.extend(hook_env);
    let instructions: Vec<&str> = opts
        .extra_args
        .as_deref()
        .unwrap_or_default()
        .windows(2)
        .filter(|pair| pair[0] == "--append-system-prompt")
        .map(|pair| pair[1].as_str())
        .collect();
    if !instructions.is_empty() {
        env.insert("NODUS_CODEX_INSTRUCTIONS".into(), instructions.join("\n\n"));
    }
    env.remove("NODUS_CODEX_PERMISSION");
    if let Some(p) = opts
        .permission
        .filter(|p| p.provider() == nodus_domain::SessionProvider::Codex)
    {
        env.insert("NODUS_CODEX_PERMISSION".into(), p.as_str().into());
    }
    if let Some(model) = &opts.model {
        env.insert("NODUS_CODEX_MODEL".into(), model.clone());
    }
    if let Some(effort) = &opts.effort {
        env.insert("NODUS_CODEX_EFFORT".into(), effort.clone());
    }
    if let Some(prompt) = &opts.initial_prompt {
        args.push("--".into());
        args.push(
            nodus_store::codex_input::save(&dir, prompt)
                .map_err(|e| e.to_string())?
                .to_string(),
        );
    }
    if relays_mcp {
        env.insert("NODUS_CODEX_MCP".into(), "1".into());
    }
    Ok(launch::Command {
        file: executable,
        args,
        env,
    })
}

impl crate::SessionsApi<'_> {
    /// Read the account's local catalog, falling back to the installed CLI's
    /// bundled models when the user hasn't opened Codex yet.
    pub async fn codex_models(&self) -> Vec<nodus_domain::CodexModel> {
        use nodus_platform::runner::{LocalRunner, RunRequest, Runner as _};
        self.nodus
            .on_core(async {
                let env = self.nodus.env().await;
                let home = env
                    .var("CODEX_HOME")
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| {
                        env.var("HOME")
                            .map(PathBuf::from)
                            .or_else(std::env::home_dir)
                            .map(|p| p.join(".codex"))
                    });
                if let Some(home) = home
                    && let Ok(bytes) = tokio::fs::read(home.join("models_cache.json")).await
                    && let Some(models) = visible_models(&bytes)
                {
                    return models;
                }
                let vars = env.spawn_env();
                let Some(cli) = nodus_platform::env::find_codex(&vars) else {
                    return Vec::new();
                };
                let request = RunRequest::new(cli.file)
                    .args(cli.args)
                    .args(["debug", "models", "--bundled"])
                    .env(vars)
                    .timeout(std::time::Duration::from_secs(5));
                match LocalRunner.run(request).await {
                    Ok(out) if out.succeeded() => visible_models(&out.stdout).unwrap_or_default(),
                    _ => Vec::new(),
                }
            })
            .await
    }

    pub fn set_codex_choice(
        &self,
        project: &str,
        session: &str,
        choice: &nodus_domain::CodexChoice,
    ) -> crate::CommandResult<()> {
        let inner = &self.nodus.inner;
        let err = |msg: &str| crate::CommandError::new("session:set-model", msg);
        let dir = inner
            .board
            .codex_directory(session)
            .ok_or_else(|| err("Invalid Codex card id"))?;
        inner.store.update(|s| {
            let node = s
                .boards
                .get_mut(project)
                .and_then(|b| b.nodes.get_mut(session))
                .filter(|n| n.kind == Some(nodus_domain::SessionKind::Codex))
                .ok_or_else(|| err("This card is no longer on the board"))?;
            nodus_store::codex_input::set_choice(&dir, choice).map_err(|e| err(&e.to_string()))?;
            choice.apply(node);
            Ok(())
        })
    }
}

fn visible_models(bytes: &[u8]) -> Option<Vec<nodus_domain::CodexModel>> {
    #[derive(serde::Deserialize)]
    struct Catalog {
        models: Vec<nodus_domain::CodexModel>,
    }
    let mut catalog: Catalog = serde_json::from_slice(bytes).ok()?;
    catalog.models.retain(|m| m.visibility == "list" && !m.slug.is_empty());
    (!catalog.models.is_empty()).then_some(catalog.models)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enables_workspace_networking_on_launch() {
        let dir = tempfile::tempdir().unwrap();
        let executable = std::env::current_exe().unwrap();
        let cli = dir.path().join(if cfg!(windows) { "codex.exe" } else { "codex" });
        std::fs::write(&cli, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let env = EnvMap::from([("PATH".into(), dir.path().to_string_lossy().into_owned())]);
        let cmd = command(
            executable,
            Some(dir.path().to_owned()),
            &launch::SpawnOptions::default(),
            env,
            EnvMap::new(),
            false,
        )
        .unwrap();
        assert_eq!(&cmd.args[3..], ["-c", "sandbox_workspace_write.network_access=true"]);
    }
}
