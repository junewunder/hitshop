//! Character-local build receipts backed by WFactory's content cache. Keep
//! run-specific logs, request paths and Kit observations out of cache entries.
mod measure;
mod preview;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::files::{
    Blocked, Exclusive, digest, direct, hash, inside, output, output_dir, read_json, relative,
    text, write,
};
use crate::host::{self, Config, Editor};
use crate::workspace::{Hashes, Workspace};

const BRIDGE: &str = include_str!("../bridges/rig.py");
const PRODUCTS: &[&str] = &[
    "mesh.fbx",
    "clip.fbx",
    "rig.json",
    "preview.png",
    "trace.json",
];

fn position_limit() -> f64 {
    0.1
}
fn rotation_limit() -> f64 {
    1.
}

#[derive(Deserialize, Serialize)]
struct RigConfig {
    armature: String,
    action: String,
    #[serde(default)]
    required: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    collection: Option<String>,
    source: PathBuf,
    #[serde(default = "position_limit")]
    cm: f64,
    #[serde(default = "rotation_limit")]
    degrees: f64,
}

struct Export<'a> {
    ws: &'a Workspace,
    name: &'a str,
    rig: RigConfig,
    rig_path: PathBuf,
    rig_digest: String,
    blender: PathBuf,
}

impl<'a> Export<'a> {
    fn new(ws: &'a Workspace, name: &'a str) -> Result<Self> {
        let config = Config::load(&ws.root)?;
        let cfg = ws.get(name)?;
        let blender = which::which(config.blender.unwrap_or_else(|| PathBuf::from("blender")))
            .map_err(|_| Blocked("Install Blender or set blender in .local/config.toml".into()))?;
        let file = cfg
            .rig
            .as_ref()
            .ok_or_else(|| Blocked(format!("{name}: configure rig in character.toml")))?;
        let rig_path = inside(&ws.root.join("shared"), file)?;
        let declaration = fs::read_to_string(&rig_path)?;
        let mut rig: RigConfig =
            toml::from_str(&declaration).with_context(|| rig_path.display().to_string())?;
        ensure!(
            rig.cm.is_finite() && rig.cm >= 0. && rig.degrees.is_finite() && rig.degrees >= 0.,
            "invalid rig tolerances"
        );
        rig.source = inside(&ws.root, &rig.source)?;
        ensure!(rig.source.is_file(), "expected a .blend or GLB file");
        Ok(Self {
            ws,
            name,
            rig,
            rig_path,
            rig_digest: hash(declaration.as_bytes()),
            blender,
        })
    }

    fn inputs(&self) -> Result<Hashes> {
        let mut inputs = self.ws.sources(self.name)?;
        inputs.insert("adapter".into(), hash(BRIDGE.as_bytes()));
        inputs.insert("blender".into(), digest(&self.blender)?);
        inputs.insert("rig".into(), digest(&self.rig_path)?);
        inputs.insert(
            "exporter".into(),
            hash(
                concat!(
                    include_str!("build.rs"),
                    include_str!("build/measure.rs"),
                    include_str!("build/preview.rs")
                )
                .as_bytes(),
            ),
        );
        inputs.insert("source".into(), digest(&self.rig.source)?);
        Ok(inputs)
    }

    fn export(&self, folder: &Path) -> Result<Value> {
        let script = folder.join("rig.py");
        fs::write(&script, BRIDGE)?;
        let path = folder.join("export.json");
        write(
            &path,
            &json!({"operation":"export","out":folder,"rig":self.rig}),
        )?;
        let command = [
            text(&self.blender)?,
            "-b",
            "--factory-startup",
            "--disable-autoexec",
            "--python-exit-code",
            "1",
            "-P",
            text(&script)?,
            "--",
            text(&path)?,
        ]
        .map(String::from);
        host::run(&self.ws.root, &command, folder, "export")?;
        let info = measure::blender(folder, &self.rig)?;
        preview::render(folder)?;
        Ok(info)
    }

    fn outputs(&self, folder: &Path) -> Result<Hashes> {
        let mut hashes = Hashes::new();
        for &name in PRODUCTS {
            let path = direct(folder, Path::new(name))?;
            ensure!(
                path.is_file() && path.metadata()?.len() > 0,
                "missing export {name}"
            );
            hashes.insert(name.into(), digest(&path)?);
        }
        Ok(hashes)
    }

    fn previous(&self, pointer: &Path, inputs: &Hashes) -> Option<Value> {
        let mut previous: Value = read_json(pointer).ok()?;
        let run = previous["run"].as_str()?;
        if run.len() != 12 || !run.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let folder = direct(pointer.parent()?, Path::new(run)).ok()?;
        if previous["status"] != "pass"
            || previous["character"] != self.name
            || previous["inputs"] != json!(inputs)
            || previous["folder"] != relative(&self.ws.root, &folder)
            || previous != read_json::<Value>(&folder.join("report.json")).ok()?
            || previous["outputs"] != json!(self.outputs(&folder).ok()?)
            || previous["rig"] != read_json::<Value>(&folder.join("rig.json")).ok()?
        {
            return None;
        }
        // An offline cache hit makes no claim about the currently installed Kit.
        previous.as_object_mut()?.remove("kit");
        previous["cached"] = json!(true);
        Some(previous)
    }
}

pub fn build(ws: &Workspace, state: &Path, name: &str, kit: bool, force: bool) -> Result<Value> {
    let start = Instant::now();
    let export = Export::new(ws, name)?;
    let dir = output_dir(&ws.root, &[name, "build"])?;
    let _lock = Exclusive::acquire(&dir)?;
    let pointer = dir.join("latest.json");
    let inputs = export.inputs()?;
    ensure!(
        inputs["rig"] == export.rig_digest,
        "Rig declaration changed while preparing the export. Retry the build."
    );
    let reuse = !force && !kit;
    #[cfg(unix)]
    let mut cache = wf::Cache::open(state)?;
    #[cfg(unix)]
    let key = cache
        .key("Hitshop FBX export")?
        .value("character", name)
        .file(&export.rig_path)
        .value("inputs", serde_json::to_vec(&inputs)?)
        .build()?;
    #[cfg(unix)]
    let entry = reuse.then(|| cache.entry(&key)).transpose()?;
    #[cfg(windows)]
    let _ = state;

    if reuse && let Some(previous) = export.previous(&pointer, &inputs) {
        #[cfg(unix)]
        if let Some(wf::Entry::Miss(writer)) = entry {
            let folder = dir.join(previous["run"].as_str().context("missing run")?);
            publish(writer, &folder, &export.outputs(&folder)?)?;
        }
        return Ok(previous);
    }

    let folder = output(&ws.root, &[name, "build"])?;
    #[cfg(unix)]
    let cached = if let Some(wf::Entry::Hit(hit)) = &entry {
        hit.copy_to(&folder)?;
        let manifest: Hashes = read_json(&folder.join("export-hashes.json"))?;
        ensure!(
            export.outputs(&folder)? == manifest,
            "cached export differs from its manifest. Run build --force"
        );
        true
    } else {
        false
    };
    #[cfg(windows)]
    let cached = false;
    let rig = if cached {
        read_json(&folder.join("rig.json"))?
    } else {
        export.export(&folder)?
    };
    let outputs = export.outputs(&folder)?;
    let mut result = json!({"status":"pass","character":name, "run":folder.file_name().and_then(|s|s.to_str()),
        "folder":relative(&ws.root,&folder),"inputs":inputs,"outputs":outputs,"rig":rig,"cached":cached});
    #[cfg(unix)]
    {
        result["cache_key"] = json!(key.hex());
    }
    if kit {
        write(
            &folder.join("request.json"),
            &json!({"namespace":format!("/Game/HitshopScratch/R{}",uuid::Uuid::new_v4().simple())}),
        )?;
        let observed = host::editor(&ws.root, &folder, Editor::Kit)?;
        let checked = measure::kit(&rig, observed)?;
        write(&folder.join("kit.json"), &checked)?;
        result["status"] = checked["status"].clone();
        result["kit"] = checked;
    }
    result["seconds"] = json!((start.elapsed().as_secs_f64() * 100.).round() / 100.);
    if export.inputs()? != inputs {
        result["status"] = json!("stale");
        result["reason"] = json!("Inputs changed during export");
    }
    write(&folder.join("report.json"), &result)?;
    if result["status"] == "pass" {
        #[cfg(unix)]
        if let Some(wf::Entry::Miss(writer)) = entry {
            publish(writer, &folder, &outputs)?;
        }
        write(&pointer, &result)?;
    }
    Ok(result)
}

#[cfg(unix)]
fn publish(writer: wf::Writer<'_>, folder: &Path, outputs: &Hashes) -> Result<()> {
    let products = tempfile::tempdir_in(folder)?;
    for (name, expected) in outputs {
        let copy = products.path().join(name);
        fs::copy(folder.join(name), &copy)?;
        ensure!(digest(&copy)? == *expected, "{name} changed during export");
    }
    write(&products.path().join("export-hashes.json"), outputs)?;
    writer.commit(products.path())?;
    Ok(())
}

pub fn drill(ws: &Workspace, state: &Path, name: &str) -> Result<Value> {
    let baseline = build(ws, state, name, false, false)?;
    let fresh = build(ws, state, name, false, true)?;
    let equal = baseline["inputs"] == fresh["inputs"]
        && baseline["rig"] == fresh["rig"]
        && baseline["status"] == "pass"
        && fresh["status"] == "pass";
    Ok(
        json!({"character":name,"status":if equal{"pass"}else{"fail"},
        "previous":baseline["folder"],"fresh":fresh["folder"]}),
    )
}

pub fn kit_check(folder: &Path) -> Result<Value> {
    measure::kit(
        &read_json(&folder.join("rig.json"))?,
        read_json(&folder.join("kit.json"))?,
    )
}
