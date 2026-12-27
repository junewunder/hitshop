//! Bundle a recorded Workshop attack so the demo also works outside a checkout.
use std::{fs, path::Path};

use anyhow::{Result, ensure};
use serde_json::{Value, json};

use crate::cases::{self, Case};
use crate::files::{atomic_write, read_json, stem, write};
use crate::images::{self, Comparison};
use crate::workspace::{Target, Workspace};

pub fn demo(out: &Path) -> Result<Value> {
    let case = Case::from_bytes(include_bytes!("../characters/clairen/cases/ftilt.toml"))?;
    let original: Vec<Value> =
        serde_json::from_slice(include_bytes!("../characters/clairen/traces/ftilt.json"))?;
    macro_rules! shots {
        ($($id:literal),+) => {
            [$((include_bytes!(concat!("../characters/clairen/references/ftilt/", $id, ".png")).as_slice(),
                include_bytes!(concat!("../characters/clairen/layers/ftilt/", $id, ".png")).as_slice())),+]
        };
    }
    let frames = shots!(
        "001", "002", "003", "004", "005", "006", "007", "008", "009", "010", "011", "012", "013",
        "014", "015", "016"
    );
    ensure!(
        original.len() == frames.len() && case.judge(&original)?["status"] == "pass",
        "the bundled forward tilt must pass before delaying it"
    );
    let before = out.join("reference");
    let after = out.join("candidate");
    let layer = out.join("isolated");
    for dir in [&before, &after, &layer] {
        fs::create_dir_all(dir)?;
    }
    // Hold the first sample for an extra tick, moving the pose, effect and
    // hitboxes together. The case and the saved reference stay untouched.
    let mut trace = Vec::new();
    for (i, &(reference, _)) in frames.iter().enumerate() {
        let frame = i + 1;
        ensure!(original[i]["frame"] == frame, "unordered demo evidence");
        let source = i.saturating_sub(1);
        let file = format!("{frame:03}.png");
        fs::write(before.join(&file), reference)?;
        fs::write(after.join(&file), frames[source].0)?;
        fs::write(layer.join(&file), frames[source].1)?;
        let mut row = original[source].clone();
        row["frame"] = json!(frame);
        trace.push(row);
    }
    write(&out.join("trace.json"), &trace)?;
    Comparison {
        title: "Lua Clairen / Forward tilt · one frame late",
        trace: &trace,
        verdict: Some(&case.judge(&trace)?),
        layer: Some(&layer),
        single: false,
    }
    .render(&before, &after, out)
}

pub fn standalone(root: &Path, check: bool) -> Result<Value> {
    let temp = tempfile::tempdir()?;
    demo(temp.path())?;
    let bytes = fs::read(temp.path().join("index.html"))?;
    let dest = root.join("Hitshop.html");
    if check {
        ensure!(
            fs::read(&dest)? == bytes,
            "Hitshop.html changed. Run hitshop standalone"
        );
    } else {
        atomic_write(&dest, &bytes)?;
    }
    Ok(json!({"status":if check {"pass"} else {"ready"},"path":"Hitshop.html"}))
}

pub fn sheet(
    ws: &Workspace,
    path: &Path,
    open: bool,
    frames: &[u32],
    boxes: bool,
) -> Result<Value> {
    let (name, path) = Target::Case.resolve(&ws.root, path)?;
    let action = stem(&path)?;
    let out = crate::files::output(&ws.root, &[&name, action])?;
    let base = ws.root.join("characters").join(&name);
    let mut before = images::evidence(&base, "references", action)?;
    let mut after = images::evidence(&base, "captures", action)?;
    let cfg = ws.get(&name)?;
    let trace_path = cases::trace_path(&path)?;
    let trace: Vec<Value> = if trace_path.is_file() {
        read_json(&trace_path)?
    } else {
        vec![]
    };
    let verdict = cases::replay(&path, None)?;
    let case = Case::load(&path)?;
    let fallback = format!("{name} / {action}");
    let title = case.raw["title"].as_str().unwrap_or(&fallback);
    let plot = cfg.rig.is_some()
        && !before.exists()
        && !after.exists()
        && trace
            .first()
            .is_some_and(|r| r.get("position_error_cm").is_some());
    if plot {
        before = out.join("plots");
        images::rig_plots(&before, &trace)?;
    }
    let single =
        plot || (!after.exists() && (cfg.poses.contains_key(action) || !case.players.is_empty()));
    if single {
        after = before.clone();
    }
    let layer = images::evidence(&base, "layers", action)?;
    if !frames.is_empty() {
        images::highlight(&out, &after, title, &trace, frames, boxes)?;
    }
    let report = Comparison {
        title,
        trace: &trace,
        verdict: Some(&verdict),
        single,
        layer: (single && !plot && layer.is_dir()).then_some(layer.as_path()),
    }
    .render(&before, &after, &out)?;
    images::inspector(&out, &report, open)
}
