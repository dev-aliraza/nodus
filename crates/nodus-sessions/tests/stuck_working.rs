//! T-21: a card left reading `working` after its turn ended, until Stop.
//!
//! The hooks and transcript lines below are what Claude Code 2.1.281 gave
//! (trimmed to the fields that matter) when the main thread started an agent
//! that sent `sleep 300` to the background, stopped it with `TaskStop`, and
//! ended. A stopped task writes no `<task-notification>` to the agent's
//! transcript, so its id stays pending (HOST-189): the agent's SubagentStop
//! holds it at work (HOST-157), and every later read holds it again
//! (HOST-193). Nothing wakes it, so only the process exiting clears it.
//!
//! Ignored until the Building rail fixes it; run with `--ignored`.

mod common;

use std::fs;
use std::sync::Arc;

use nodus_domain::SessionStatus;
use nodus_sessions::agents::{Agents, list_agent_files};
use nodus_sessions::hooks::{StatusMachine, TokioClock};
use serde_json::{Value, json};

const SESSION: &str = "S";
const AGENT: &str = "a6282398d95ff001e";
const TASK: &str = "b9e795u35";
/// 2026-12-01T07:07:09.000Z, when the turn began.
const START: f64 = 1_796_108_829_000.0;

fn transcript() -> String {
    let lines = [
        json!({"type": "user", "isSidechain": true, "agentId": AGENT, "timestamp": "2026-12-01T07:07:09.498Z",
            "message": {"role": "user", "content": "Step 1: run `sleep 300` in the background. Step 2: stop it. Step 3: reply stopped."}}),
        json!({"type": "assistant", "isSidechain": true, "agentId": AGENT, "timestamp": "2026-12-01T07:07:12.010Z",
            "message": {"role": "assistant", "stop_reason": "tool_use", "content": [
                {"type": "tool_use", "id": "toolu_1", "name": "Bash", "input": {"command": "sleep 300", "run_in_background": true}}]}}),
        json!({"type": "user", "isSidechain": true, "agentId": AGENT, "timestamp": "2026-12-01T07:07:12.106Z",
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1",
                "content": format!("Command running in background with ID: {TASK}.")}]},
            "toolUseResult": {"stdout": "", "stderr": "", "interrupted": false, "backgroundTaskId": TASK}}),
        json!({"type": "assistant", "isSidechain": true, "agentId": AGENT, "timestamp": "2026-12-01T07:07:15.453Z",
            "message": {"role": "assistant", "stop_reason": "tool_use", "content": [
                {"type": "tool_use", "id": "toolu_2", "name": "TaskStop", "input": {"task_id": TASK}}]}}),
        json!({"type": "user", "isSidechain": true, "agentId": AGENT, "timestamp": "2026-12-01T07:07:15.548Z",
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_2",
                "content": format!("{{\"message\":\"Successfully stopped task: {TASK} (sleep 300)\",\"task_id\":\"{TASK}\"}}")}]},
            "toolUseResult": {"message": format!("Successfully stopped task: {TASK} (sleep 300)"), "task_id": TASK,
                "task_type": "local_bash", "command": "sleep 300"}}),
        json!({"type": "assistant", "isSidechain": true, "agentId": AGENT, "timestamp": "2026-12-01T07:07:16.626Z",
            "message": {"role": "assistant", "stop_reason": "end_turn", "content": [{"type": "text", "text": "stopped"}]}}),
    ];
    lines.iter().map(|line| format!("{line}\n")).collect()
}

#[tokio::test(start_paused = true)]
#[ignore = "T-21: an agent whose background task was stopped stays working"]
async fn a_turn_whose_agent_stopped_its_background_task_ends_done() {
    let home = tempfile::tempdir().unwrap();
    let dir = home
        .path()
        .join(".claude")
        .join("projects")
        .join("-repo")
        .join(SESSION)
        .join("subagents");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("agent-{AGENT}.jsonl"));
    fs::write(&file, transcript()).unwrap();

    let clock = Arc::new(TokioClock::starting_at(START));
    let agents = Agents::new(home.path(), clock.clone());
    let machine = StatusMachine::new(Arc::new(common::Log::default()), clock, {
        let agents = agents.clone();
        move |file: &str| agents.has_pending_work(file)
    });
    let agent = |extra: Value| {
        let mut payload = json!({"agent_id": AGENT, "agent_type": "general-purpose"});
        payload
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        payload
    };
    let tool = |name: &str| json!({"tool_name": name});

    machine.process_started(SESSION, SessionStatus::Done);
    // The main thread starts the agent, which runs in the background, and ends its turn.
    machine.receive_hook("UserPromptSubmit", SESSION, &json!({}), None);
    machine.receive_hook("PreToolUse", SESSION, &tool("Agent"), None);
    machine.receive_hook("SubagentStart", SESSION, &agent(json!({})), None);
    machine.receive_hook("PostToolUse", SESSION, &tool("Agent"), None);
    machine.receive_hook("Stop", SESSION, &json!({"stop_hook_active": false}), None);
    // The agent sends `sleep 300` to the background, stops it, and ends.
    for name in ["Bash", "TaskStop"] {
        machine.receive_hook("PreToolUse", SESSION, &agent(tool(name)), None);
        machine.receive_hook("PostToolUse", SESSION, &agent(tool(name)), None);
    }
    let transcript_path = json!({"agent_transcript_path": file.to_str().unwrap(), "last_assistant_message": "stopped"});
    machine.receive_hook("SubagentStop", SESSION, &agent(transcript_path), None);
    // Its report wakes the main thread, which answers and ends its turn.
    machine.receive_hook("UserPromptSubmit", SESSION, &json!({}), None);
    machine.receive_hook("Stop", SESSION, &json!({"stop_hook_active": false}), None);

    // Nothing is running: the agent's only task was stopped, and every turn ended.
    assert_eq!(machine.status(SESSION), SessionStatus::Done, "after the last Stop");
    // The card reads its agents again on every change (HOST-193).
    let read = agents.read_agents(&machine, SESSION, &list_agent_files(&dir));
    assert_eq!(
        read[0].status,
        SessionStatus::Done,
        "the agent, read from its transcript"
    );
    assert_eq!(machine.status(SESSION), SessionStatus::Done, "after reading the agents");
}
