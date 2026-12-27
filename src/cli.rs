//! The same typed arguments and application logic serve people, checks and jobs.
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use rayon::prelude::*;
use serde_json::{Value, json};

use crate::files::{output, problem, read, read_json, relative, slug, write};
use crate::workspace::{Target, Workspace, scaffold};
use crate::{build, cases, demo, history, images, quality, runtime, tas};

#[derive(Args)]
struct Empty {}

#[derive(Args)]
struct Demo {
    #[arg(value_parser = ["clairen"])]
    character: Option<String>,
    /// Open the inspector in the default browser.
    #[arg(long)]
    open: bool,
}

#[derive(Args)]
struct Standalone {
    /// Fail if the committed Hitshop.html is out of date. Write nothing.
    #[arg(long)]
    check: bool,
}

#[derive(Args)]
struct Compare {
    before: PathBuf,
    after: PathBuf,
    /// JSON array of candidate frame samples.
    #[arg(long)]
    trace: Option<PathBuf>,
    /// Additional directory of paired, isolated effect frames.
    #[arg(long)]
    layer: Option<PathBuf>,
    #[arg(long)]
    open: bool,
}

#[derive(Args)]
struct Strip {
    character: String,
    #[arg(value_name = "MOVE")]
    action: String,
    /// Also write a one-row PNG of up to six selected frames, e.g. 7,8,10,12.
    #[arg(long, value_delimiter = ',')]
    frames: Vec<u32>,
    /// Draw hitboxes from the trace on the selected PNG only.
    #[arg(long, requires = "frames")]
    boxes: bool,
    #[arg(long)]
    open: bool,
}

#[derive(Args)]
struct Inspect {
    report: PathBuf,
    #[arg(long)]
    open: bool,
}

#[derive(Args)]
struct File {
    path: PathBuf,
}

#[derive(Args)]
struct Capture {
    path: PathBuf,
    #[command(flatten)]
    stills: runtime::play::Stills,
}

#[derive(Args)]
struct Inputs {
    path: PathBuf,
    #[arg(required = true)]
    palettes: Vec<String>,
    #[arg(long, default_value_t = 120)]
    start: u32,
}

#[derive(Args)]
struct Name {
    character: String,
}

#[derive(Args)]
struct Validate {
    character: String,
    /// Judge this saved assets.json without launching the editor.
    #[arg(long)]
    saved: Option<PathBuf>,
}

#[derive(Args)]
struct Changes {
    #[arg(default_value = "HEAD")]
    base: String,
}

#[derive(Args)]
struct Plan {
    #[arg(required = true)]
    paths: Vec<PathBuf>,
}

#[derive(Args)]
struct Batch {
    /// Omit for the full roster. Build and drill default to rigs without manual_build.
    characters: Vec<String>,
    /// Parallel characters. The Mod Kit and live runner stay serial.
    #[arg(long, default_value = "1")]
    jobs: NonZeroUsize,
}

#[derive(Args)]
struct Test {
    #[command(flatten)]
    batch: Batch,
    /// Replay only this move for the selected characters.
    #[arg(long = "move", value_name = "MOVE")]
    action: Option<String>,
    /// Override a single recording. Requires one character and --move.
    #[arg(long)]
    trace: Option<PathBuf>,
}

#[derive(Args)]
struct Build {
    #[command(flatten)]
    batch: Batch,
    /// Also reimport into a temporary Mod Kit namespace.
    #[arg(long)]
    kit: bool,
    /// Bypass the incremental build.
    #[arg(long)]
    force: bool,
}

#[derive(Args)]
struct Particles {
    rule: PathBuf,
    images: PathBuf,
}

#[derive(Args)]
struct Review {
    report: PathBuf,
    #[arg(value_enum)]
    decision: Decision,
    #[arg(long, default_value = "")]
    note: String,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Decision {
    Approve,
    Reject,
    Status,
}

// WFactory passes only the selected command's ArgMatches to its function.
// Register each typed operation separately, without parsing argv a second time.
macro_rules! commands {
    ($($variant:ident($args:ty) => $name:literal, $help:literal;)+) => {
        #[derive(clap::Subcommand)]
        enum Action {
            $(#[command(name=$name, about=$help)]
            $variant($args),)+
        }

        #[cfg(unix)]
        pub fn register(mut factory: wf::Factory) -> wf::Factory {
            use clap::FromArgMatches;
            $(factory = factory.command_with_exit_code(
                <$args>::augment_args(clap::Command::new($name).about($help).display_order(0)),
                2, |matches, hand| {
                    let action = Action::$variant(<$args>::from_arg_matches(matches)?);
                    let data = execute(action, &std::env::current_dir()?, hand.state_dir()).unwrap_or_else(problem);
                    hand.show(&human(&data), &data)?;
                    Ok(exit_code(&data))
                }
            );)+
            factory
        }
    }
}

commands! {
    Demo(Demo) => "demo", "Inspect a deliberately delayed Clairen forward tilt";
    Compare(Compare) => "compare", "Pair two numbered PNG directories and measure each change";
    Strip(Strip) => "strip", "Inspect a saved case and its reference and candidate frames";
    Inspect(Inspect) => "inspect", "Open a previously generated inspector";
    Clip(File) => "clip", "Encode consecutive PNGs as FFV1 and verify every decoded byte";
    Inputs(Inputs) => "inputs", "Save a TASMaster script for manual playback";
    New(Name) => "new", "Scaffold an empty character in your fork";
    List(Empty) => "list", "Show character IDs and moves";
    Budget(Empty) => "budget", "Check roster-wide article names and clip counts";
    Cost(File) => "cost", "Summarize repeated timing samples in milliseconds";
    Validate(Validate) => "validate", "Check installed attack and hurtbox assets or a saved readback";
    KitCheck(File) => "kit-check", "Recheck saved rig.json and kit.json in a build folder";
    Changes(Changes) => "case-changes", "Review changed tests, expectations and baselines against Git";
    Plan(Plan) => "plan", "Find characters affected by the specified paths";
    Test(Test) => "test", "Replay recorded samples against authored move expectations";
    Build(Build) => "build", "Export and verify a Blender rig and action";
    Drill(Batch) => "drill", "Compare incremental and fresh rig readback";
    Sweep(Batch) => "sweep", "Run the playable cases in the Kit or use a configured runtime";
    Capture(Capture) => "capture", "Play one input case, observe a session or use a configured runtime";
    Pose(File) => "pose", "Sample a Mod Kit attack and its hitbox attachments outside play";
    Finish(File) => "finish", "Judge a manually returned editor capture";
    Particles(Particles) => "particles", "Judge visibility in isolated PNGs";
    Isolate(File) => "isolate", "Render and inspect a single effect";
    Export(File) => "export", "Build one character by manifest path";
    Sheet(File) => "sheet", "Generate a frame inspector by case path";
    Review(Review) => "review", "Record or inspect a decision on a report";
    Standalone(Standalone) => "standalone", "Regenerate or check the browser-only Hitshop.html";
}

#[derive(clap::Parser)]
#[command(version, about, name = "hitshop")]
struct Cli {
    /// Print one machine-readable JSON result.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    action: Action,
}

/// Show Workshop commands first. WFactory still handles every invocation of a
/// command, including "help" for the full factory command list.
#[cfg(unix)]
pub fn workshop_help() -> Option<ExitCode> {
    use clap::CommandFactory;
    let mut args = std::env::args_os().skip(1);
    if let Some(arg) = args.next()
        && (args.next().is_some() || (arg != "-h" && arg != "--help"))
    {
        return None;
    }
    let result = Cli::command()
        .disable_help_subcommand(true)
        .after_help("Try  hitshop demo --open  or  hitshop test --jobs 2\nUse  hitshop help  for all WFactory commands, including describe, run-check and mcp.")
        .print_help();
    Some(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(windows)]
pub fn windows() -> ExitCode {
    use clap::Parser;
    let cli = Cli::parse();
    let data = std::env::current_dir()
        .map_err(anyhow::Error::from)
        .and_then(|root| execute(cli.action, &root, &root.join(".wf")))
        .unwrap_or_else(problem);
    if cli.json {
        println!("{data}");
    } else {
        println!("{}", human(&data));
    }
    exit_code(&data)
}

fn execute(action: Action, root: &Path, state: &Path) -> Result<Value> {
    let ws = || Workspace::load(root);
    match action {
        Action::Demo(a) => {
            let folder = output(root, &["demo"])?;
            let data = demo::demo(&folder)?;
            images::inspector(&folder, &data, a.open)
        }
        Action::Standalone(a) => demo::standalone(root, a.check),
        Action::Compare(a) => {
            let folder = output(root, &["compare"])?;
            let trace: Vec<Value> = a
                .trace
                .as_deref()
                .map(read_json)
                .transpose()?
                .unwrap_or_default();
            let data = images::Comparison {
                trace: &trace,
                layer: a.layer.as_deref(),
                ..Default::default()
            }
            .render(&a.before, &a.after, &folder)?;
            images::inspector(&folder, &data, a.open)
        }
        Action::Strip(a) => {
            let path = Target::Case.path(slug(&a.character)?, slug(&a.action)?);
            demo::sheet(&ws()?, &path, a.open, &a.frames, a.boxes)
        }
        Action::Sheet(a) => demo::sheet(&ws()?, &a.path, false, &[], false),
        Action::Inspect(a) => {
            let folder = if a.report.is_dir() {
                a.report
            } else {
                ensure!(
                    a.report.file_name().is_some_and(|p| p == "index.html"),
                    "choose the inspector directory"
                );
                a.report
                    .parent()
                    .context("choose the inspector directory")?
                    .to_owned()
            };
            let data = read_json(&folder.join("report.json"))?;
            images::inspector(&folder, &data, true)
        }
        Action::Clip(a) => images::lossless(&a.path, &output(root, &["clip"])?, root),
        Action::Inputs(a) => tas::export(root, &a.path, &a.palettes, a.start),
        Action::New(a) => scaffold(root, &a.character),
        Action::List(_) => Ok(json!({"characters":ws()?.list()?})),
        Action::Budget(_) => quality::budget(&ws()?),
        Action::Cost(a) => quality::costs(&a.path),
        Action::Validate(a) => quality::assets(&ws()?, &a.character, a.saved.as_deref()),
        Action::KitCheck(a) => build::kit_check(&a.path),
        Action::Changes(a) => history::changes(root, &a.base),
        Action::Plan(a) => Ok(json!({"affected":ws()?.affected(&a.paths)?})),
        Action::Particles(a) => images::visibility(&a.images, &read(&a.rule)?),
        Action::Capture(a) => runtime::capture(&ws()?, &a.path, &a.stills),
        Action::Pose(a) => crate::pose::record(&ws()?, &a.path),
        Action::Finish(a) => runtime::finish(&ws()?, &a.path),
        Action::Isolate(a) => runtime::isolate(&ws()?, &a.path),
        Action::Export(a) => {
            let (name, _) = Target::Manifest.resolve(root, &a.path)?;
            build::build(&ws()?, state, &name, false, false)
        }
        Action::Review(a) => history::review(&a.report, a.decision, &a.note),
        Action::Test(a) => {
            if let Some(item) = &a.action {
                slug(item)?;
            }
            let ws = ws()?;
            let names = a.batch.names(&ws)?;
            ensure!(
                a.trace.is_none() || names.len() == 1 && a.action.is_some(),
                "--trace needs one character and --move"
            );
            a.batch.run(&ws, "test", false, |name| {
                moves(&ws, name, a.action.as_deref(), false, |path| {
                    cases::replay(path, a.trace.as_deref())
                })
            })
        }
        Action::Sweep(mut a) => {
            let ws = ws()?;
            let builtin = crate::host::Config::load(root)?.runtime.is_empty();
            if builtin && a.characters.is_empty() {
                a.characters = ws
                    .roster
                    .iter()
                    .filter(|(_, cfg)| cfg.play.is_some() || cfg.observe.is_some())
                    .map(|(id, _)| id.clone())
                    .collect();
            }
            a.run(&ws, "sweep", true, |name| {
                let cfg = ws.get(name)?;
                moves(
                    &ws,
                    name,
                    None,
                    builtin && cfg.play.is_some() && cfg.observe.is_none(),
                    |path| runtime::capture(&ws, path, &Default::default()),
                )
            })
        }
        Action::Build(a) => {
            let ws = ws()?;
            a.batch.run(&ws, "build", a.kit, |name| {
                Ok(vec![build::build(&ws, state, name, a.kit, a.force)?])
            })
        }
        Action::Drill(a) => {
            let ws = ws()?;
            a.run(&ws, "drill", false, |name| {
                Ok(vec![build::drill(&ws, state, name)?])
            })
        }
    }
}

fn moves(
    ws: &Workspace,
    name: &str,
    item: Option<&str>,
    playback_only: bool,
    run: impl Fn(&Path) -> Result<Value>,
) -> Result<Vec<Value>> {
    let mut items = match item {
        Some(id) => vec![id.to_string()],
        None => ws.cases(name)?,
    };
    if playback_only {
        let mut playable = Vec::new();
        for action in items {
            let path = ws.root.join(Target::Case.path(name, &action));
            if !cases::Case::load(&path)?.players.is_empty() {
                playable.push(action);
            }
        }
        items = playable;
    }
    if items.is_empty() {
        return Ok(vec![
            json!({"character":name,"status":"untested","reason":"No cases"}),
        ]);
    }
    let mut rows = Vec::new();
    for action in items {
        let path = Target::Case.path(name, &action);
        let mut row = Target::Case
            .resolve(&ws.root, &path)
            .and_then(|(_, p)| run(&p))
            .unwrap_or_else(problem);
        row["character"] = json!(name);
        row["move"] = json!(action);
        rows.push(row);
    }
    Ok(rows)
}

impl Batch {
    fn names<'a>(&'a self, ws: &'a Workspace) -> Result<Vec<&'a String>> {
        if self.characters.is_empty() {
            return Ok(ws.roster.keys().collect());
        }
        let mut seen = BTreeSet::new();
        for id in &self.characters {
            ws.get(id)?;
            ensure!(seen.insert(id), "duplicate character {id}");
        }
        Ok(self.characters.iter().collect())
    }

    fn run(
        &self,
        ws: &Workspace,
        op: &str,
        serial: bool,
        run: impl Fn(&str) -> Result<Vec<Value>> + Sync,
    ) -> Result<Value> {
        let mut names = self.names(ws)?;
        if self.characters.is_empty() && matches!(op, "build" | "drill") {
            names.retain(|name| {
                let cfg = &ws.roster[*name];
                cfg.rig.is_some() && !cfg.manual_build
            });
            ensure!(
                !names.is_empty(),
                "no default rigs to {op}. Specify a character ID"
            );
        }
        let count = if serial {
            1
        } else {
            self.jobs.get().min(names.len())
        };
        let process = |name: &&String| {
            run(name).unwrap_or_else(|e| {
                let mut row = problem(e);
                row["character"] = json!(name);
                vec![row]
            })
        };
        let rows: Vec<_> = if count == 1 {
            names.iter().flat_map(process).collect()
        } else {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(count).build()?;
            pool.install(|| names.par_iter().flat_map_iter(process).collect())
        };
        let status = if rows.iter().all(|r| r["status"] == "pass") {
            "pass"
        } else if rows
            .iter()
            .any(|r| r["status"] == "blocked" || r["status"] == "error")
        {
            "blocked"
        } else {
            "incomplete"
        };
        let mut data = json!({"status":status,"results":rows});
        let report = output(&ws.root, &[op])?.join("report.json");
        write(&report, &data)?;
        data["report"] = json!(relative(&ws.root, &report));
        Ok(data)
    }
}

pub fn characters(list: &BTreeMap<String, Vec<String>>) -> String {
    list.iter()
        .map(|(name, moves)| {
            if moves.is_empty() {
                format!("{name} (no cases)")
            } else {
                format!("{name} {}", moves.join(" "))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn exit_code(data: &Value) -> ExitCode {
    match data["status"].as_str() {
        Some("blocked" | "untested" | "pending" | "stale" | "error") => ExitCode::from(2),
        Some("fail" | "incomplete" | "reject") => ExitCode::FAILURE,
        _ => ExitCode::SUCCESS,
    }
}

fn human(data: &Value) -> String {
    if let Some(list) = data.get("characters")
        && let Ok(list) = serde_json::from_value(list.clone())
    {
        return characters(&list);
    }
    if data["mode"] == "live" {
        return human(&json!({"results":[data]}));
    }
    if let Some(rows) = data["results"].as_array() {
        let mut lines = Vec::new();
        for row in rows {
            let mut parts = vec![row["status"].as_str().unwrap_or("error").to_uppercase()];
            for k in ["character", "move", "folder", "reason"] {
                if let Some(s) = row[k].as_str() {
                    parts.push(s.into());
                }
            }
            if row["cached"] == true {
                parts.push("(cached)".to_owned());
            }
            lines.push(parts.join(" "));
            if let Some(first) = row["failures"].get(0) {
                lines.push(failure(first));
            }
            if let Some(strip) = row["strip"].as_str() {
                lines.push(strip.to_owned());
            }
            if row["missing"].as_array().is_some_and(|a| !a.is_empty()) {
                lines.push(format!("  missing frames {}", row["missing"]));
            }
            for msg in row["kit"]["errors"].as_array().into_iter().flatten() {
                lines.push(format!("  {msg}"));
            }
        }
        if let Some(path) = data["report"].as_str() {
            lines.push(path.to_owned());
        }
        return lines.join("\n");
    }
    if let Some(path) = data["inspector"].as_str() {
        let mut lines = vec![if data["single"] == true {
            format!("{} frames", data["frames"])
        } else {
            format!(
                "{} frames · first visual change {}",
                data["frames"],
                data["first_change"]
                    .as_u64()
                    .map_or_else(|| "none".into(), |n| format!("on frame {n}"))
            )
        }];
        if let Some(status) = data["verdict"]["status"].as_str() {
            lines.push(format!("Verdict {status}"));
        }
        if let Some(first) = data["verdict"]["failures"].get(0) {
            lines.push(failure(first));
        }
        if let Some(strip) = data["strip"].as_str() {
            lines.push(strip.into());
        }
        lines.push(path.into());
        return lines.join("\n");
    }
    if let (Some(status), Some(reason)) = (data["status"].as_str(), data["reason"].as_str()) {
        return format!("{} {reason}", status.to_uppercase());
    }
    serde_json::to_string_pretty(data).unwrap_or_else(|_| data.to_string())
}

fn failure(first: &Value) -> String {
    format!(
        "  frame {} · {} expected {}, observed {}",
        first["frame"],
        first["field"].as_str().unwrap_or("field"),
        first["expected"],
        first["observed"]
    )
}
