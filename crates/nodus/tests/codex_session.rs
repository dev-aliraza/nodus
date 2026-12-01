//! Exercise the same executable and stdin protocol used by the desktop session host.

#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

const THREAD: &str = "2bac1a1f-d734-4021-a5e0-e95de982ec21";

fn run_card(dir: &Path, script: &Path, prompt: &str, typed: &str) {
    let first = nodus_store::codex_input::save(dir, prompt).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_nodus"))
        .arg("codex-session")
        .arg(dir)
        .arg("/bin/sh")
        .arg(script)
        .args(["--", &first.to_string()])
        .current_dir(dir)
        .env("NODUS_SESSION", "fa51e06c-2562-47a1-beec-1d97f4c0aedf")
        .env("NODUS_PORT", "1")
        .env("NODUS_TOKEN", "local-test")
        .env_remove("NODUS_CODEX_MCP")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(typed.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn resumes_the_cards_own_thread_and_preserves_long_multiline_prompts() {
    let fixture = tempfile::tempdir().unwrap();
    let dir = fixture.path();
    let script = dir.join("cli.sh");
    fs::write(
        &script,
        format!(
            r#"
set -eu
echo "$*" >> launches
cat > latest-prompt
echo '{{"type":"thread.started","thread_id":"{THREAD}"}}'
echo '{{"type":"item.completed","item":{{"type":"agent_message","text":"test reply"}}}}'
echo '{{"type":"turn.completed"}}'
"#
        ),
    )
    .unwrap();
    let long = format!("-line one\n{}\nline three", "é".repeat(6000));
    let input = nodus_store::codex_input::save(dir, &long).unwrap();
    run_card(dir, &script, "start", &format!("/nodus-input {input}\n"));
    assert_eq!(fs::read_to_string(dir.join("latest-prompt")).unwrap(), long);
    assert_eq!(fs::read_to_string(dir.join("thread-id")).unwrap(), THREAD);
    run_card(dir, &script, "after restart", "");
    assert_eq!(
        fs::read_to_string(dir.join("launches")).unwrap(),
        format!("exec --json -\nexec --json resume {THREAD} -\nexec --json resume {THREAD} -\n")
    );
    let transcript = fs::read_to_string(dir.join("chat.jsonl")).unwrap();
    let records: Vec<Value> = transcript.lines().map(|s| serde_json::from_str(s).unwrap()).collect();
    assert_eq!(records.len(), 6);
    assert_eq!(records[2]["message"]["content"], long);
    assert_eq!(records[5]["message"]["content"][0]["text"], "test reply");
    assert!(!dir.join(format!("input-{input}")).exists());
}

#[test]
fn a_silent_command_failure_keeps_its_exit_code_and_the_final_reply() {
    let fixture = tempfile::tempdir().unwrap();
    let dir = fixture.path();
    let script = dir.join("cli.sh");
    fs::write(&script, r#"
cat >/dev/null
echo '{"type":"item.completed","item":{"type":"command_execution","command":"test -f report","status":"failed","exit_code":1,"aggregated_output":""}}'
echo '{"type":"item.completed","item":{"type":"agent_message","text":"The report is missing."}}'
echo '{"type":"turn.completed"}'
"#).unwrap();
    run_card(dir, &script, "Check the report", "");
    let transcript = fs::read_to_string(dir.join("chat.jsonl")).unwrap();
    let records: Vec<Value> = transcript
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let result = &records[2]["message"]["content"][0];
    assert_eq!(result["is_error"], true);
    assert_eq!(result["content"], "Command exited with status 1");
    assert_eq!(records[3]["message"]["content"][0]["text"], "The report is missing.");
}

#[test]
fn applies_card_model_and_effort_at_each_turn_boundary() {
    let fixture = tempfile::tempdir().unwrap();
    let dir = fixture.path();
    nodus_store::codex_input::set_choice(dir, &nodus_domain::CodexChoice::new(Some("first-model"), Some("high")))
        .unwrap();
    let script = dir.join("cli.sh");
    fs::write(
        &script,
        format!(
            r#"
set -eu
printf '%s\n' "$*" >> launches
cat >/dev/null
echo '{{"type":"thread.started","thread_id":"{THREAD}"}}'
echo '{{"model":"second-model","effort":null}}' > choice.json
"#
        ),
    )
    .unwrap();
    run_card(dir, &script, "first", "second\n");
    assert_eq!(
        fs::read_to_string(dir.join("launches")).unwrap(),
        format!(
            "-c model_reasoning_effort=\"high\" exec --json --model first-model -\nexec --json resume {THREAD} --model second-model -\n"
        )
    );
}

#[test]
fn routes_card_permissions_on_start_and_resume_and_relays_approval_decisions() {
    use nodus_domain::{CodexChoice, SessionPermission};
    let fixture = tempfile::tempdir().unwrap();
    let dir = fixture.path();
    let script = dir.join("app-server.sh");
    fs::write(
        &script,
        format!(
            r#"
set -eu
test "$1" = app-server
read -r initialize
echo '{{"id":1,"result":{{}}}}'
read -r initialized
read -r thread
echo "$thread" >> threads
echo '{{"id":2,"result":{{"thread":{{"id":"{THREAD}"}}}}}}'
read -r turn
echo '{{"id":3,"result":{{}}}}'
echo '{{"id":77,"method":"item/commandExecution/requestApproval","params":{{"command":"echo example"}}}}'
read -r decision
echo "$decision" >> decisions
echo '{{"method":"item/completed","params":{{"item":{{"type":"agentMessage","text":"Finished"}}}}}}'
echo '{{"method":"turn/completed","params":{{"turn":{{"status":"completed"}}}}}}'
"#
        ),
    )
    .unwrap();
    for (permission, answer) in [
        (SessionPermission::Ask, "n\n"),
        (SessionPermission::ApproveForMe, "yes\n"),
        (SessionPermission::FullAccess, "\n"),
    ] {
        nodus_store::codex_input::set_choice(
            dir,
            &CodexChoice {
                permission: Some(permission),
                ..Default::default()
            },
        )
        .unwrap();
        run_card(dir, &script, "run", answer);
    }
    let read = |name| {
        fs::read_to_string(dir.join(name))
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str::<Value>(s).unwrap())
            .collect::<Vec<_>>()
    };
    let threads = read("threads");
    assert_eq!(threads[0]["method"], "thread/start");
    assert_eq!(threads[1]["method"], "thread/resume");
    assert_eq!(threads[2]["params"]["threadId"], THREAD);
    for (thread, (policy, reviewer, sandbox)) in threads.iter().zip([
        ("on-request", "user", "workspace-write"),
        ("on-request", "auto_review", "workspace-write"),
        ("never", "user", "danger-full-access"),
    ]) {
        assert_eq!(thread["params"]["approvalPolicy"], policy);
        assert_eq!(thread["params"]["approvalsReviewer"], reviewer);
        assert_eq!(thread["params"]["sandbox"], sandbox);
    }
    let decisions = read("decisions");
    assert_eq!(decisions[0]["result"]["decision"], "decline");
    assert_eq!(decisions[1]["result"]["decision"], "accept");
    assert_eq!(decisions[2]["result"]["decision"], "decline");
}
