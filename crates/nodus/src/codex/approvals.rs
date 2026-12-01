//! The exec frontend cannot ask its caller for approval. Use the CLI's stdio
//! app-server protocol for explicit permission profiles, keeping the card's
//! existing thread and routing human decisions to its PTY.
use super::Card;
use nodus_domain::{CodexChoice, SessionPermission};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use uuid::Uuid;

fn send(out: &mut impl Write, message: Value) -> io::Result<()> {
    serde_json::to_writer(&mut *out, &message)?;
    out.write_all(b"\n")?;
    out.flush()
}

impl Card {
    pub(super) fn approval_turn(
        &mut self,
        mut command: Command,
        prompt: &str,
        input: &mut impl BufRead,
        existing: Option<Uuid>,
        choice: &CodexChoice,
        permission: SessionPermission,
    ) -> io::Result<()> {
        let (policy, reviewer, sandbox) = match permission {
            SessionPermission::Ask => ("on-request", "user", "workspace-write"),
            SessionPermission::ApproveForMe => ("on-request", "auto_review", "workspace-write"),
            SessionPermission::FullAccess => ("never", "user", "danger-full-access"),
            _ => return Err(io::Error::other("Invalid Codex permission")),
        };
        let mut child = command
            .arg("app-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let result = (|| {
            let mut out = child.stdin.take().expect("piped stdin");
            let stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
            send(
                &mut out,
                json!({"id":1,"method":"initialize","params":{
                    "clientInfo":{"name":"nodus","title":"Nodus","version":env!("CARGO_PKG_VERSION")},
                    "capabilities":{}
                }}),
            )?;
            let mut thread = existing;
            for line in stdout.lines() {
                let message: Value = serde_json::from_str(&line?)?;
                let params = &message["params"];
                if let Some(method) = message["method"].as_str() {
                    if let Some(id) = message.get("id") {
                        let response = self.approval_response(method, params, input)?;
                        let reply = match response {
                            Some(result) => json!({"id":id,"result":result}),
                            None => json!({"id":id,"error":{"code":-32601,"message":"Unsupported client request"}}),
                        };
                        send(&mut out, reply)?;
                    } else if params
                        .get("threadId")
                        .and_then(Value::as_str)
                        .is_some_and(|id| thread.is_none() || id.parse::<Uuid>().ok() != thread)
                    {
                        continue;
                    } else if method == "item/completed" {
                        let mut item = params["item"].clone();
                        let kind = match item["type"].as_str() {
                            Some("agentMessage") => "agent_message",
                            Some("commandExecution") => {
                                item["aggregated_output"] = item["aggregatedOutput"].take();
                                item["exit_code"] = item["exitCode"].take();
                                "command_execution"
                            }
                            Some("fileChange") => "file_change",
                            Some("mcpToolCall") => "mcp_tool_call",
                            _ => continue,
                        };
                        item["type"] = json!(kind);
                        self.completed(&item)?;
                    } else if method == "turn/completed" {
                        return match params["turn"]["status"].as_str() {
                            Some("completed") => Ok(()),
                            _ => Err(io::Error::other(
                                params["turn"]["error"]["message"]
                                    .as_str()
                                    .unwrap_or("Codex turn interrupted"),
                            )),
                        };
                    }
                    continue;
                }
                if let Some(error) = message.get("error") {
                    return Err(io::Error::other(
                        error["message"].as_str().unwrap_or("Codex request failed"),
                    ));
                }
                match message["id"].as_u64() {
                    Some(1) => {
                        send(&mut out, json!({"method":"initialized"}))?;
                        let mut params = json!({"approvalPolicy":policy,"approvalsReviewer":reviewer,"sandbox":sandbox,
                            "model":choice.model, "cwd":std::env::current_dir()?});
                        let method = if let Some(id) = existing {
                            params["threadId"] = json!(id);
                            "thread/resume"
                        } else {
                            "thread/start"
                        };
                        send(&mut out, json!({"id":2,"method":method,"params":params}))?;
                    }
                    Some(2) => {
                        let id: Uuid = serde_json::from_value(message["result"]["thread"]["id"].clone())?;
                        if existing.is_some_and(|old| old != id) {
                            return Err(io::Error::other("Unexpected Codex thread id"));
                        }
                        if existing.is_none() {
                            let tmp = self.directory.join("thread-id.tmp");
                            std::fs::write(&tmp, id.to_string())?;
                            std::fs::rename(tmp, self.directory.join("thread-id"))?;
                        }
                        thread = Some(id);
                        send(
                            &mut out,
                            json!({"id":3,"method":"turn/start","params":{"threadId":id,
                            "effort":choice.effort,"input":[{"type":"text","text":prompt}]}}),
                        )?;
                    }
                    _ => {}
                }
            }
            Err(io::Error::other("Codex disconnected before finishing the turn"))
        })();
        if result.is_err() {
            let _ = child.kill();
        }
        child.wait()?;
        result
    }

    fn approval_response(&self, method: &str, params: &Value, input: &mut impl BufRead) -> io::Result<Option<Value>> {
        let description = match method {
            "item/commandExecution/requestApproval" => "Run this command?",
            "item/fileChange/requestApproval" => "Allow this file change?",
            "item/permissions/requestApproval" => "Grant these permissions for this turn?",
            "mcpServer/elicitation/request" => "Allow this MCP request?",
            _ => return Ok(None),
        };
        writeln!(io::stdout(), "\n{description}")?;
        // Render terminal control characters in untrusted command strings as JSON escapes.
        for key in [
            "command",
            "cwd",
            "reason",
            "grantRoot",
            "permissions",
            "networkApprovalContext",
            "serverName",
            "message",
            "url",
            "requestedSchema",
        ] {
            if let Some(value) = params.get(key).filter(|v| !v.is_null()) {
                writeln!(io::stdout(), "{key}: {value}")?;
            }
        }
        let form = method == "mcpServer/elicitation/request"
            && params["mode"] == "form"
            && params["requestedSchema"]["properties"]
                .as_object()
                .is_some_and(|fields| !fields.is_empty());
        if form {
            write!(
                io::stdout(),
                "Enter the requested fields as JSON, or press Enter to decline: "
            )?;
        } else {
            write!(io::stdout(), "Approve once? [y/N] ")?;
        }
        io::stdout().flush()?;
        self.hook("PermissionRequest");
        let mut answer = String::new();
        input.read_line(&mut answer)?;
        let yes = matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes");
        self.hook("PostToolUse");
        Ok(Some(if method == "mcpServer/elicitation/request" {
            if form {
                match serde_json::from_str::<Value>(answer.trim()) {
                    Ok(content) if content.is_object() => json!({"action":"accept","content":content}),
                    _ => json!({"action":"decline"}),
                }
            } else if yes {
                json!({"action":"accept","content":{}})
            } else {
                json!({"action":"decline"})
            }
        } else if method == "item/permissions/requestApproval" {
            json!({"scope":"turn","permissions":if yes {params["permissions"].clone()} else {json!({})}})
        } else {
            json!({"decision":if yes {"accept"} else {"decline"}})
        }))
    }
}
