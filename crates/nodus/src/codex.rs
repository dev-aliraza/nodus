//! Runs inside a card's PTY, owned by the normal session host. Codex owns
//! its thread history. Nodus keeps the thread id and a display transcript
//! under its own profile, so two cards in the same checkout resume independently.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::blocking::Client;
use serde_json::{Value, json};
use uuid::Uuid;

mod approvals;

struct Card {
    directory: PathBuf,
    cli: String,
    prefix: Vec<String>,
    id: Uuid,
    port: u16,
    token: String,
    http: Client,
    transcript: File,
}

pub fn run(args: &[String]) -> io::Result<()> {
    let [directory, cli, args @ ..] = args else {
        return Err(io::Error::other("Missing Codex launch arguments"));
    };
    let directory = PathBuf::from(directory);
    let (prefix, first_id) = match args.iter().position(|a| a == "--") {
        Some(i) => (&args[..i], args.get(i + 1).cloned()),
        None => (args, None),
    };
    let var = |name: &str| std::env::var(name).map_err(io::Error::other);
    nodus_store::codex_input::create_directory(&directory)?;
    let mut card = Card {
        transcript: OpenOptions::new()
            .append(true)
            .create(true)
            .open(directory.join("chat.jsonl"))?,
        directory,
        cli: cli.clone(),
        prefix: prefix.to_vec(),
        id: var("NODUS_SESSION")?.parse().map_err(io::Error::other)?,
        port: var("NODUS_PORT")?.parse().map_err(io::Error::other)?,
        token: var("NODUS_TOKEN")?,
        http: Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(2))
            .build()
            .map_err(io::Error::other)?,
    };
    let mut next = first_id.map(|id| read_input(&card.directory, &id)).transpose()?;
    let mut input = io::stdin().lock();
    writeln!(io::stdout(), "OpenAI Codex")?;
    loop {
        let prompt = match next.take() {
            Some(prompt) => prompt,
            None => {
                write!(io::stdout(), "> ")?;
                io::stdout().flush()?;
                let Some(text) = read_prompt(&mut input)? else { break };
                if let Some(id) = text.strip_prefix("/nodus-input ").and_then(|s| s.parse::<Uuid>().ok()) {
                    match nodus_store::codex_input::take(&card.directory, id) {
                        Ok(prompt) => prompt,
                        Err(err) => {
                            writeln!(io::stderr(), "Could not read the board message: {err}")?;
                            continue;
                        }
                    }
                } else {
                    text
                }
            }
        };
        if prompt.trim().is_empty() {
            continue;
        }
        card.message("user", &prompt)?;
        card.hook("UserPromptSubmit");
        if let Err(err) = card.turn(&prompt, &mut input) {
            let error = format!("Codex: {err}");
            card.message("assistant", &error)?;
            writeln!(io::stderr(), "{error}")?;
        }
        next = card
            .hook("Stop")
            .and_then(|v| nodus_domain::queued_text(v.get("reason")?.as_str()?).map(str::to_owned));
    }
    Ok(())
}

fn read_input(dir: &Path, id: &str) -> io::Result<String> {
    nodus_store::codex_input::take(dir, id.parse().map_err(io::Error::other)?)
}

/// Keep newlines inside a paste from the card terminal.
fn read_prompt(input: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();
    if input.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    if line.starts_with("\x1b[200~") {
        while !line.trim_end_matches(['\r', '\n']).ends_with("\x1b[201~") {
            if input.read_line(&mut line)? == 0 {
                return Ok(None);
            }
        }
        line = line
            .trim_end_matches(['\r', '\n'])
            .trim_start_matches("\x1b[200~")
            .strip_suffix("\x1b[201~")
            .unwrap_or("")
            .to_owned();
    } else {
        line.truncate(line.trim_end_matches(['\r', '\n']).len());
    }
    Ok(Some(line))
}

impl Card {
    fn hook(&self, event: &str) -> Option<Value> {
        let url = format!("http://{}:{}/hook", Ipv4Addr::LOCALHOST, self.port);
        self.http
            .post(url)
            .bearer_auth(&self.token)
            .query(&[
                ("sid", self.id.to_string()),
                ("evt", event.to_owned()),
                ("reply", "1".to_owned()),
            ])
            .json(&json!({}))
            .send()
            .ok()?
            .json()
            .ok()
    }

    fn message(&mut self, role: &str, text: &str) -> io::Result<()> {
        let content = if role == "assistant" {
            json!([{"type":"text","text":text}])
        } else {
            json!(text)
        };
        self.record(role, &content)
    }

    fn record(&mut self, role: &str, content: &Value) -> io::Result<()> {
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as f64;
        let line = json!({"type":role, "uuid":Uuid::new_v4(), "sessionId":self.id,
            "timestamp":nodus_transcripts::date::to_iso_string(at), "message":{"role":role,"content":content}});
        serde_json::to_writer(&mut self.transcript, &line)?;
        self.transcript.write_all(b"\n")?;
        self.transcript.flush()
    }

    /// Translate completed operations into the tool rows the board already
    /// knows how to display. Codex item ids are scoped to a turn.
    fn completed(&mut self, item: &Value) -> io::Result<()> {
        let (name, input, output) = match item["type"].as_str() {
            Some("agent_message") => {
                if let Some(text) = item["text"].as_str() {
                    self.message("assistant", text)?;
                    writeln!(io::stdout(), "{text}")?;
                }
                return Ok(());
            }
            Some("command_execution") => (
                "Bash".to_owned(),
                json!({"command":item["command"]}),
                match (item["aggregated_output"].as_str(), item["exit_code"].as_i64()) {
                    (Some(output), _) if !output.trim().is_empty() => output.to_owned(),
                    (_, Some(code)) if code != 0 => format!("Command exited with status {code}"),
                    _ => String::new(),
                },
            ),
            Some("file_change") => (
                "File changes".to_owned(),
                json!({"changes":item["changes"]}),
                String::new(),
            ),
            Some("mcp_tool_call") => (
                format!(
                    "mcp__{}__{}",
                    item["server"].as_str().unwrap_or_default(),
                    item["tool"].as_str().unwrap_or_default()
                ),
                item["arguments"].clone(),
                item.get("result")
                    .filter(|r| !r.is_null())
                    .or_else(|| item.get("error"))
                    .map(Value::to_string)
                    .unwrap_or_default(),
            ),
            _ => return Ok(()),
        };
        let id = Uuid::new_v4();
        let failed = item["status"] == "failed" || item["exit_code"].as_i64().is_some_and(|c| c != 0);
        writeln!(io::stdout(), "{name} {input}")?;
        if !output.is_empty() {
            writeln!(io::stdout(), "{output}")?;
        }
        self.record(
            "assistant",
            &json!([{"type":"tool_use","id":id,"name":name,"input":input}]),
        )?;
        self.record(
            "user",
            &json!([{"type":"tool_result","tool_use_id":id,"is_error":failed,"content":output}]),
        )
    }

    fn turn(&mut self, prompt: &str, input: &mut impl BufRead) -> io::Result<()> {
        let thread_file = self.directory.join("thread-id");
        let existing = read_thread(&thread_file)?;
        let mut command = Command::new(&self.cli);
        command.args(&self.prefix);
        if let Ok(instructions) = std::env::var("NODUS_CODEX_INSTRUCTIONS") {
            command.args([
                "-c",
                &format!("developer_instructions={}", serde_json::to_string(&instructions)?),
            ]);
        }
        if std::env::var_os("NODUS_CODEX_MCP").is_some() {
            command.args([
                "-c",
                &format!("mcp_servers.nodus.url=\"http://127.0.0.1:{}/mcp\"", self.port),
                "-c",
                "mcp_servers.nodus.bearer_token_env_var=\"NODUS_TOKEN\"",
                "-c",
                "mcp_servers.nodus.env_http_headers={\"X-Nodus-Session\"=\"NODUS_SESSION\"}",
            ]);
        }
        let choice = nodus_store::codex_input::choice(&self.directory)?.unwrap_or_else(|| nodus_domain::CodexChoice {
            permission: std::env::var("NODUS_CODEX_PERMISSION")
                .ok()
                .as_deref()
                .and_then(nodus_domain::SessionPermission::parse),
            ..nodus_domain::CodexChoice::new(
                std::env::var("NODUS_CODEX_MODEL").ok().as_deref(),
                std::env::var("NODUS_CODEX_EFFORT").ok().as_deref(),
            )
        });
        if let Some(permission) = choice
            .permission
            .filter(|p| p.provider() == nodus_domain::SessionProvider::Codex)
        {
            return self.approval_turn(command, prompt, input, existing, &choice, permission);
        }
        if let Some(effort) = choice.effort {
            command.args([
                "-c",
                &format!("model_reasoning_effort={}", serde_json::to_string(&effort)?),
            ]);
        }
        command.args(["exec", "--json"]);
        if let Some(id) = existing {
            command.args(["resume", &id.to_string()]);
        }
        if let Some(model) = choice.model {
            command.arg("--model").arg(model);
        }
        // Stdin carries arbitrary text, including prompts starting with a dash.
        let mut child = command.arg("-").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let result = (|| {
            child.stdin.take().expect("piped stdin").write_all(prompt.as_bytes())?;
            let mut failure = None;
            for line in BufReader::new(child.stdout.take().expect("piped stdout")).lines() {
                let event: Value = serde_json::from_str(&line?)?;
                match event["type"].as_str() {
                    Some("thread.started") => {
                        let id: Uuid = event["thread_id"]
                            .as_str()
                            .unwrap_or("")
                            .parse()
                            .map_err(io::Error::other)?;
                        if existing.is_some_and(|old| old != id) {
                            return Err(io::Error::other("Unexpected Codex thread id"));
                        }
                        if existing.is_none() {
                            let temp = self.directory.join("thread-id.tmp");
                            fs::write(&temp, id.to_string())?;
                            fs::rename(temp, &thread_file)?;
                        }
                    }
                    Some("item.completed") => self.completed(&event["item"])?,
                    Some("turn.failed") => {
                        failure = Some(event["error"]["message"].as_str().unwrap_or("Turn failed").to_owned());
                    }
                    Some("error") => writeln!(io::stderr(), "{}", event["message"].as_str().unwrap_or("Codex error"))?,
                    _ => {}
                }
            }
            if let Some(error) = failure {
                return Err(io::Error::other(error));
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = child.kill();
        }
        let status = child.wait()?;
        result?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "CLI exited with {status}. See the card terminal for details."
            )))
        }
    }
}

fn read_thread(file: &Path) -> io::Result<Option<Uuid>> {
    match fs::read_to_string(file) {
        Ok(text) => text.trim().parse().map(Some).map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
