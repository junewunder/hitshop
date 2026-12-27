use std::path::Path;

use anyhow::Result;
use serde_json::Value;

use crate::cases;
use crate::files::{read_json, stem};
use crate::images::{self, Comparison};
use crate::workspace::{Target, Workspace};

pub fn sheet(ws: &Workspace, path: &Path, open: bool) -> Result<Value> {
    let (name, path) = Target::Case.resolve(&ws.root, path)?;
    let action = stem(&path)?;
    let out = crate::files::output(&ws.root, &[&name, action])?;
    let base = ws.root.join("characters").join(&name);
    let before = base.join("references").join(action);
    let after = base.join("captures").join(action);
    let trace_path = cases::trace_path(&path)?;
    let trace: Vec<Value> = if trace_path.is_file() {
        read_json(&trace_path)?
    } else {
        vec![]
    };
    let verdict = cases::replay(&path, None)?;
    let report = Comparison {
        title: &format!("{name} / {action}"),
        trace: &trace,
        verdict: Some(&verdict),
        ..Default::default()
    }
    .render(&before, &after, &out)?;
    images::inspector(&out, &report, open)
}
