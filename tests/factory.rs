//! Exercise the actual factory binary and the JSON-RPC transport. The fixtures
//! need no installed wf, tracker account, editor, worker or model.
#![cfg(unix)]
mod support;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdout, Stdio};

use serde_json::{Value, json};
use support::Fork;

fn checkout() -> Fork {
    let fork = Fork::new();
    fork.copy("characters/clairen", "characters/clairen");
    fork.copy("characters/armando", "characters/armando");
    fork.copy("tests/diagnostics/out", "out");
    fork.git(&["init", "-b", "main"]);
    fork.write(".gitignore", ".wf/\nout/\n");
    fork.git(&["add", "characters", "shared", ".gitignore"]);
    fork.git(&["commit", "-m", "fixtures"]);
    fork
}

#[test]
fn the_factory_declares_its_commands_checks_jobs_and_tools() {
    let fork = checkout();
    let info = fork.run(0, &["describe"]);
    assert_eq!(info["factory"], "hitshop");
    let checks = info["checks"].as_array().unwrap();
    for check in [
        "workspace",
        "cases",
        "roster",
        "regression",
        "inspector",
        "lint",
        "format",
    ] {
        let row = checks.iter().find(|c| c["check"] == check).unwrap();
        let cmd = row["command"].as_str().unwrap();
        assert!(!cmd.contains("python") && !cmd.contains("uv run") && !cmd.contains("just "));
    }
    let jobs = info["jobs"].as_array().unwrap();
    for job in [
        "export", "strip", "capture", "pose", "isolate", "drill", "sweep",
    ] {
        let row = jobs.iter().find(|j| j["job"] == job).unwrap();
        assert_eq!(row["target"].is_string(), !matches!(job, "drill" | "sweep"));
        assert!(row["command"].as_str().unwrap().contains("hitshop "));
    }
    for name in ["character_cases", "frame_sample", "explain_case"] {
        assert!(
            info["tools"]["list"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["tool"] == name && t["chosen_by"] == "factory")
        );
    }
    let version = fork.command().arg("--version").output().unwrap();
    assert!(
        String::from_utf8(version.stdout)
            .unwrap()
            .contains("66ddaba8dc41c54377121066a049b0dca4f4d0de")
    );
}

struct Server {
    process: Child,
    output: BufReader<ChildStdout>,
    id: u32,
}

impl Server {
    fn start(fork: &Fork) -> Self {
        let mut process = fork
            .command()
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        let mut server = Self {
            process,
            output,
            id: 0,
        };
        let initialized = server.request(
            "initialize",
            json!({
            "protocolVersion":"2025-06-18","capabilities":{},
            "clientInfo":{"name":"hitshop-regression","version":"1"}}),
        );
        assert!(
            initialized["instructions"]
                .as_str()
                .unwrap()
                .contains("character_cases")
        );
        server.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        server
    }

    fn send(&mut self, request: &Value) {
        let input = self.process.stdin.as_mut().unwrap();
        writeln!(input, "{request}").unwrap();
        input.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(&json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params}));
        loop {
            let mut line = String::new();
            assert!(
                self.output.read_line(&mut line).unwrap() > 0,
                "MCP closed early"
            );
            let reply: Value = serde_json::from_str(&line).unwrap();
            if reply.get("id").is_none() {
                continue;
            }
            assert_eq!(reply["id"], self.id);
            assert!(reply.get("error").is_none(), "{reply}");
            return reply["result"].clone();
        }
    }

    fn call(&mut self, name: &str, args: Value, refused: bool) -> String {
        let result = self.request("tools/call", json!({"name":name,"arguments":args}));
        assert_eq!(result["isError"], refused, "{result}");
        result["content"][0]["text"].as_str().unwrap().to_string()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.process.stdin.take();
        let _ = self.process.wait();
    }
}

#[test]
fn mcp_serves_native_examples_and_refuses_outside_paths() {
    let fork = checkout();
    fork.write(
        "characters/alpha/traces/jab.json",
        r#"[{"frame":8,"hit":true}]"#,
    );
    let mut server = Server::start(&fork);
    let tools = server.request("tools/list", json!({}));
    for name in [
        "frame_sample",
        "character_cases",
        "explain_case",
        "start_job",
        "run_check",
    ] {
        assert!(
            tools["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["name"] == name),
            "{name}"
        );
    }
    assert!(
        server
            .call("character_cases", json!({}), false)
            .contains("alpha jab")
    );
    let sample = server.call(
        "frame_sample",
        json!({"character":"alpha","move":"jab","frame":8}),
        false,
    );
    assert!(sample.contains("\"hit\": true"));
    let sample = server.call(
        "frame_sample",
        json!({"character":"clairen","move":"ftilt","frame":9}),
        false,
    );
    assert!(sample.contains("TIPPER_STUN") && sample.contains("307.92"));
    for (name, state) in [
        ("tipper_miss", "IDLE"),
        ("tipper_shield", "SHIELD_STUN"),
        ("tipper_hit", "HITSTUN_MEDIUM"),
    ] {
        let captured = server.call(
            "frame_sample",
            json!({"character":"clairen","move":name,"frame":38}),
            false,
        );
        assert!(captured.contains(&format!(r#""p2.state": "{state}""#)));
        assert!(captured.contains(r#""sim_tick": 278"#));
    }
    assert!(
        server
            .call(
                "frame_sample",
                json!({"character":"../out","move":"jab","frame":8}),
                true
            )
            .contains("invalid ID")
    );
    assert!(
        server
            .call(
                "frame_sample",
                json!({"character":"alpha","move":"jab","frame":7}),
                true
            )
            .contains("missing")
    );
    assert!(
        server
            .call("explain_case", json!({"report":"out/report.json"}), false)
            .contains("\"frame\": 8")
    );
    for report in [
        "README.md",
        "out/../secret/report.json",
        "/etc/report.json",
        "out/settings.json",
    ] {
        assert!(
            server
                .call("explain_case", json!({"report":report}), true)
                .contains("choose an out/ report")
        );
    }
    let bad = server.call(
        "start_job",
        json!({"name":"strip","target":"characters/alpha/effects/spark.toml"}),
        true,
    );
    assert!(bad.contains("wrong target"), "{bad}");
}

#[test]
fn symlinks_cannot_make_local_files_into_mcp_evidence() {
    use std::os::unix::fs::symlink;
    let fork = checkout();
    let private = tempfile::tempdir().unwrap();
    let secret = private.path().join("report.json");
    // A word such as "private" also occurs in ordinary macOS temporary paths.
    let marker = uuid::Uuid::new_v4().to_string();
    std::fs::write(&secret, json!({"status":marker}).to_string()).unwrap();
    symlink(private.path(), fork.path("out/escape")).unwrap();
    symlink(&secret, fork.path("characters/alpha/traces/escape.json")).unwrap();
    fork.write(
        ".local/trace.json",
        json!([{"frame":8,"note":marker}]).to_string(),
    );
    symlink(
        fork.path(".local/trace.json"),
        fork.path("characters/alpha/traces/redirect.json"),
    )
    .unwrap();
    symlink(
        fork.path("characters/alpha/cases/jab.toml"),
        fork.path("characters/alpha/cases/other.toml"),
    )
    .unwrap();
    let mut server = Server::start(&fork);
    for text in [
        server.call(
            "explain_case",
            json!({"report":"out/escape/report.json"}),
            true,
        ),
        server.call(
            "frame_sample",
            json!({"character":"alpha","move":"escape","frame":8}),
            true,
        ),
        server.call(
            "frame_sample",
            json!({"character":"alpha","move":"redirect","frame":8}),
            true,
        ),
        server.call(
            "start_job",
            json!({"name":"strip","target":"characters/alpha/cases/other.toml"}),
            true,
        ),
    ] {
        assert!(!text.contains(&marker), "returned protected file contents");
        for dir in [private.path(), fork.0.path()] {
            assert!(!text.contains(dir.to_str().unwrap()), "{text}");
        }
    }
}

#[test]
fn supervised_operator_check_and_targeted_job_produce_real_evidence() {
    let fork = checkout();
    fork.write(".local/config/wf/machine.toml", "job_runner='supervisor'\n");
    let result = fork
        .command()
        .args(["run-check", "cases", "--restart"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(fork.path("out/test").is_dir());
    let mut server = Server::start(&fork);
    let started = server.call(
        "start_job",
        json!({"name":"strip","target":"characters/clairen/cases/ftilt.toml"}),
        false,
    );
    let jobs = fork.run(0, &["job", "list"]);
    let id = jobs
        .as_array()
        .unwrap()
        .iter()
        .find(|j| {
            j["spec"]["command"][1] == "sheet"
                && j["spec"]["command"][2] == "characters/clairen/cases/ftilt.toml"
        })
        .unwrap_or_else(|| panic!("{started} {jobs}"))["id"]
        .clone();
    let ended = server.call("job", json!({"id":id,"wait_seconds":60}), false);
    assert!(ended.contains("index.html"), "{ended}");
    let run = std::fs::read_dir(fork.path("out/clairen/ftilt"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(run.join("index.html").is_file());
    let report = fork.json(run.join("report.json").to_str().unwrap());
    assert_eq!(report["verdict"]["status"], "pass");
    assert_eq!(report["single"], true);
    assert_eq!(report["layer"], true);
    assert_eq!(report["frames"][8]["sample"]["reach_cm"], 307.92);
}
