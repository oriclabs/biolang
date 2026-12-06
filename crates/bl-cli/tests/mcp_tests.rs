//! `bl mcp` as an assistant sees it: a child process spoken to in JSON-RPC
//! over stdin and stdout.
//!
//! An assistant decides what code to run, so by default the server confines it
//! the way `bl run <url>` confines a fetched script: files under the working
//! folder, network reads, and no programs, environment or uploads. `--allow`
//! widens that and `--trust` lifts it.

use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Start `bl mcp` in `dir` with `args`, send `calls` as tools/call requests,
/// and return each reply's (isError, text).
fn mcp(dir: &Path, args: &[&str], calls: &[(&str, Value)]) -> Vec<(bool, String)> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bl"))
        .current_dir(dir)
        .env("USERPROFILE", dir)
        .env("HOME", dir)
        .arg("--no-gpu")
        .arg("mcp")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("bl mcp starts");
    {
        let stdin = child.stdin.as_mut().unwrap();
        let mut send = |message: Value| {
            writeln!(stdin, "{message}").unwrap();
        };
        send(json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {}}));
        for (i, (name, arguments)) in calls.iter().enumerate() {
            send(json!({
                "jsonrpc": "2.0",
                "id": i + 1,
                "method": "tools/call",
                "params": {"name": name, "arguments": arguments}
            }));
        }
    }
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let replies: Vec<Value> = stdout
        .lines()
        .map(|line| {
            serde_json::from_str(line).unwrap_or_else(|e| {
                panic!("stdout carried a line that is not JSON-RPC ({e}): {line}")
            })
        })
        .collect();
    assert_eq!(
        replies.len(),
        calls.len() + 1,
        "stdout: {stdout}\nstderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    replies[1..]
        .iter()
        .map(|reply| {
            (
                reply["result"]["isError"].as_bool().unwrap(),
                reply["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .to_string(),
            )
        })
        .collect()
}

#[test]
fn by_default_code_from_an_assistant_cannot_start_programs() {
    let dir = tempfile::tempdir().unwrap();
    let replies = mcp(
        dir.path(),
        &[],
        &[("eval", json!({"code": "shell(\"echo hi\")"}))],
    );
    let (failed, text) = &replies[0];
    assert!(failed, "{text}");
    assert!(text.contains("subprocess"), "{text}");
}

#[test]
fn by_default_run_file_cannot_read_outside_the_working_folder() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let script = elsewhere.path().join("secret.bl");
    std::fs::write(&script, "42").unwrap();
    let inside = dir.path().join("ok.bl");
    std::fs::write(&inside, "41 + 1").unwrap();
    let replies = mcp(
        dir.path(),
        &[],
        &[
            ("run_file", json!({"path": script.to_string_lossy()})),
            ("run_file", json!({"path": inside.to_string_lossy()})),
        ],
    );
    assert!(
        replies[0].0,
        "a file outside the folder was read: {}",
        replies[0].1
    );
    assert!(!replies[1].0, "{}", replies[1].1);
}

#[test]
fn allow_and_trust_widen_what_code_may_do() {
    let dir = tempfile::tempdir().unwrap();
    let shell = [("eval", json!({"code": "trim(shell(\"echo hi\").stdout)"}))];
    for args in [&["--allow", "subprocess"][..], &["--trust"][..]] {
        let replies = mcp(dir.path(), args, &shell);
        assert!(!replies[0].0, "{args:?}: {}", replies[0].1);
        assert!(replies[0].1.contains("hi"), "{args:?}: {}", replies[0].1);
    }
}

#[test]
fn an_unknown_capability_is_refused_before_the_server_starts() {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_bl"))
        .current_dir(dir.path())
        .args(["--no-gpu", "mcp", "--allow", "everything"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("everything") && stderr.contains("subprocess"),
        "{stderr}"
    );
}

#[test]
fn root_chooses_the_folder_code_is_confined_to_and_relative_paths_start_there() {
    let started_in = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("counts.txt"), "17").unwrap();
    let root = project.path().to_string_lossy().to_string();
    let replies = mcp(
        started_in.path(),
        &["--root", &root],
        &[("eval", json!({"code": "trim(read_text(\"counts.txt\"))"}))],
    );
    assert!(!replies[0].0, "{}", replies[0].1);
    assert!(replies[0].1.contains("17"), "{}", replies[0].1);
}
