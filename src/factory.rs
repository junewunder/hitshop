//! Hitshop's WFactory surface. Jobs and checks use this exact executable, even
//! when a different version of wf or hitshop happens to be on PATH.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;
use wf::{
    Checkout, Factory, JobTarget, MustRunTests, Run, RunCheck, SessionTool, SignedDuration, ToolFn,
};

use crate::files::{direct, read_json, slug};
use crate::workspace::{Target, Workspace};

pub fn factory() -> Result<Factory> {
    let exe = wf::executable()?
        .into_os_string()
        .into_string()
        .map_err(|_| anyhow::anyhow!("expected a UTF-8 executable path"))?;
    let mut factory = Factory::new("hitshop")
        .built_from("Cargo.toml", env!("CARGO_BIN_NAME"))
        .ground_rules("Use character_cases to find moves. A saved replay is not a live capture. Read the verdict in visual reports. Keep local settings, private assets and run evidence out of commits. Only the author approves a new reference.");
    for (name, argv, minutes) in [
        ("workspace", vec![exe.as_str(), "list"], 1),
        ("cases", vec![&exe, "test", "--jobs", "2"], 2),
        ("roster", vec![&exe, "budget"], 1),
        ("regression", vec!["cargo", "test", "--locked"], 15),
        ("format", vec!["cargo", "fmt", "--all", "--", "--check"], 2),
        (
            "lint",
            vec![
                "cargo",
                "clippy",
                "--locked",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
            15,
        ),
        ("inspector", vec![&exe, "standalone", "--check"], 2),
    ] {
        factory = factory.operator_check(RunCheck {
            name: name.into(),
            command: argv.into_iter().map(String::from).collect(),
            time_limit: SignedDuration::from_mins(minutes),
            memory_max: None,
            memory_needed: None,
            slots: vec![],
            keyed: None,
            red_at_base: None,
            must_run_tests: MustRunTests::OnATarget,
        });
    }
    for (job, op, slot, minutes) in [
        ("strip", "sheet", None, 2),
        ("export", "export", Some("blender"), 15),
        ("capture", "capture", Some("modkit"), 45),
        ("pose", "pose", Some("modkit"), 30),
        ("isolate", "isolate", Some("modkit"), 30),
        ("drill", "drill", Some("blender"), 60),
        ("sweep", "sweep", Some("modkit"), 120),
    ] {
        factory = factory.operator_job(Run {
            name: job.into(),
            command: vec![exe.clone(), op.into()],
            time_limit: SignedDuration::from_mins(minutes),
            memory_max: None,
            memory_needed: None,
            slots: slot.into_iter().map(String::from).collect(),
        });
    }
    for (job, kind, description) in [
        ("strip", Target::Case, "characters/ID/cases/MOVE.toml"),
        ("capture", Target::Case, "characters/ID/cases/MOVE.toml"),
        ("pose", Target::Case, "characters/ID/cases/MOVE.toml"),
        ("export", Target::Manifest, "characters/ID/character.toml"),
        (
            "isolate",
            Target::Effect,
            "characters/ID/effects/EFFECT.toml",
        ),
    ] {
        factory = factory.job_target(JobTarget {
            job: job.into(),
            description: description.into(),
            args: move |root: &Path, target: &str| {
                let path = Path::new(target);
                if path.is_absolute() {
                    return Err(format!("expected {description}"));
                }
                kind.resolve(root, path).map_err(|e| format!("{e:#}"))?;
                Ok(vec![target.to_owned()])
            },
        });
    }
    let id = json!({"type":"string","pattern":"^[a-z][a-z0-9_-]{0,47}$"});
    for (name, description, properties, handler) in [
        (
            "character_cases",
            "List character IDs and their move cases",
            json!({}),
            character_cases as Reader,
        ),
        (
            "frame_sample",
            "Read a single recorded move frame from a character trace",
            json!({"character":id, "move":id, "frame":{"type":"integer","minimum":1}}),
            frame_sample,
        ),
        (
            "explain_case",
            "Show the first mismatch and nearby samples from an out/ report.json or result.json",
            json!({"report":{"type":"string","description":"Workspace-relative report path"}}),
            explain_case,
        ),
    ] {
        let required: Vec<_> = properties
            .as_object()
            .context("expected tool fields")?
            .keys()
            .collect();
        factory = factory.tool(SessionTool {
            name:name.into(),description:description.into(),
            input_schema:json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}),
            call: ToolFn::Anywhere(handler),
        });
    }
    Ok(crate::cli::register(factory))
}

type Reader = fn(&Checkout<'_>, &Value) -> Result<String, String>;

fn character_cases(checkout: &Checkout<'_>, _: &Value) -> Result<String, String> {
    Workspace::load(checkout.root)
        .and_then(|ws| ws.list())
        .map(|list| crate::cli::characters(&list))
        .map_err(|e| format!("{e:#}"))
}

fn frame_sample(checkout: &Checkout<'_>, args: &Value) -> Result<String, String> {
    sample(checkout.root, args).map_err(|e| format!("{e:#}"))
}

fn sample(root: &Path, args: &Value) -> Result<String> {
    let name = slug(args["character"].as_str().context("missing character")?)?;
    let action = slug(args["move"].as_str().context("missing move")?)?;
    let frame = args["frame"]
        .as_u64()
        .filter(|&f| f > 0)
        .context("expected a one-based frame")?;
    let rel = Path::new("characters")
        .join(name)
        .join("traces")
        .join(format!("{action}.json"));
    let path = direct(root, &rel).map_err(|_| anyhow::anyhow!("no recording"))?;
    let rows: Vec<Value> = read_json(&path)?;
    let mut found = rows
        .iter()
        .filter(|row| row["frame"].as_u64() == Some(frame));
    let first = found.next().context("missing or ambiguous sample")?;
    ensure!(found.next().is_none(), "missing or ambiguous sample");
    Ok(serde_json::to_string_pretty(first)?)
}

fn explain_case(checkout: &Checkout<'_>, args: &Value) -> Result<String, String> {
    explain(checkout.root, args).map_err(|e| format!("{e:#}"))
}

fn explain(root: &Path, args: &Value) -> Result<String> {
    let path = Path::new(args["report"].as_str().context("choose an out/ report")?);
    let rel = path.strip_prefix("out").context("choose an out/ report")?;
    ensure!(
        matches!(
            rel.file_name().and_then(|s| s.to_str()),
            Some("report.json" | "result.json")
        ),
        "choose an out/ report"
    );
    let path = direct(root, path).context("choose an out/ report")?;
    ensure!(path.is_file(), "no report");
    let data: Value = read_json(&path)?;
    let single = data
        .get("verdict")
        .filter(|v| v.is_object())
        .unwrap_or(&data);
    let results = data["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(single));
    let mut lines = Vec::new();
    for row in results {
        let mut summary = json!({});
        for key in [
            "character",
            "move",
            "reason",
            "status",
            "context",
            "missing",
        ] {
            if let Some(value) = row.get(key) {
                summary[key] = value.clone();
            }
        }
        if let Some(first) = row["failures"].get(0) {
            summary["first_failure"] = first.clone();
        }
        lines.push(summary);
    }
    Ok(serde_json::to_string_pretty(&lines)?)
}
