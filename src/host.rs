//! Process and host boundaries. No shell expansion or editor imports in Hitshop.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::files::{Blocked, Exclusive, read, read_json, relative, text};

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub blender: Option<PathBuf>,
    pub kit: Option<PathBuf>,
    pub runtime: Vec<String>,
    editor_runner: Vec<String>,
    gui_runner: Vec<String>,
}

impl Config {
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join(".local/config.toml");
        if path.try_exists()? {
            read(&path)
        } else {
            Ok(Self::default())
        }
    }

    pub fn lock(&self, root: &Path) -> Result<Exclusive> {
        let path = self
            .kit
            .as_ref()
            .map(|kit| root.join(kit).join("Project/Saved/Hitshop"))
            .unwrap_or_else(|| root.join(".local/runtime"));
        Exclusive::acquire(&path)
    }
}

pub fn run(root: &Path, command: &[String], folder: &Path, label: &str) -> Result<()> {
    let log = folder.join(format!("{label}.log"));
    let limit = Duration::from_secs(900);
    #[cfg(unix)]
    let success = {
        let env = std::env::vars_os()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
            .collect();
        let result = wf_os::run_in_a_group(&env, root, command, limit)
            .map_err(|e| anyhow::anyhow!("{label}: {}", e.why()))?;
        fs::write(&log, result.output_tail)?;
        result.code == Some(0)
    };
    #[cfg(windows)]
    let success = {
        use wait_timeout::ChildExt;
        let (program, args) = command.split_first().context("empty command")?;
        let output = fs::File::create(&log)?;
        let mut child = std::process::Command::new(program)
            .args(args)
            .current_dir(root)
            .stdin(std::process::Stdio::null())
            .stdout(output.try_clone()?)
            .stderr(output)
            .spawn()?;
        match child.wait_timeout(limit)? {
            Some(status) => status.success(),
            None => {
                child.kill()?;
                child.wait()?;
                anyhow::bail!("{label} timed out");
            }
        }
    };
    ensure!(success, "{label} failed. Read {}", relative(root, &log));
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
pub enum Editor {
    Observe,
    Play,
    Isolate,
    Kit,
    Assets,
}

impl Editor {
    fn bridge(self) -> (&'static str, &'static str) {
        match self {
            Self::Observe => ("observe", include_str!("../bridges/observe.py")),
            Self::Play => ("play", include_str!("../bridges/play.py")),
            Self::Isolate => ("isolate", include_str!("../bridges/isolate.py")),
            Self::Kit => ("kit", include_str!("../bridges/kit.py")),
            Self::Assets => ("assets", include_str!("../bridges/assets.py")),
        }
    }
}

pub fn editor(root: &Path, folder: &Path, mode: Editor) -> Result<Value> {
    let cfg = Config::load(root)?;
    let kit = cfg
        .kit
        .as_ref()
        .map(|path| root.join(path))
        .filter(|path| path.join("Project/Rivals2.uproject").is_file())
        .ok_or_else(|| Blocked("Set kit in .local/config.toml to your Mod Kit folder".into()))?;
    let (name, source) = mode.bridge();
    let gui = matches!(mode, Editor::Observe | Editor::Play | Editor::Isolate);
    let runner = if gui {
        &cfg.gui_runner
    } else {
        &cfg.editor_runner
    };
    let script = folder.join(format!("{name}.py"));
    fs::write(&script, source)?;
    let boot = folder.join("run_in_editor.py");
    if runner.is_empty() {
        let argv = json!([script, folder]);
        fs::write(
            &boot,
            format!(
                "import sys,runpy\nsys.argv={argv}\nrunpy.run_path(sys.argv[0],run_name='__main__')\n"
            ),
        )?;
        if gui {
            return Err(Blocked(format!("Run {} with the Mod Kit's Execute Python Script command. Then run hitshop finish {}",
                boot.display(),relative(root,folder))).into());
        }
    }
    let _lock = cfg.lock(root)?;
    let command = if !runner.is_empty() {
        let mut argv = runner.clone();
        argv.extend([text(&script)?.to_owned(), text(folder)?.to_owned()]);
        argv
    } else if cfg!(windows) {
        vec![
            text(&kit.join("Engine/Binaries/Win64/UnrealEditor-Cmd.exe"))?.into(),
            text(&kit.join("Project/Rivals2.uproject"))?.into(),
            "-run=pythonscript".into(),
            format!("-script={}", boot.display()),
            "-unattended".into(),
            "-nullrhi".into(),
            "-nosteam".into(),
        ]
    } else {
        return Err(
            Blocked("Configure editor_runner for this platform and operation".into()).into(),
        );
    };
    if let Err(launcher_error) = run(root, &command, folder, name) {
        // Some launchers propagate a script error as a non-zero exit. Keep the
        // specific editor diagnostic (for example, an ambiguous player name).
        check_error(folder)?;
        return Err(launcher_error);
    }
    let report = folder.join(if matches!(mode, Editor::Observe | Editor::Play) {
        "capture.json".to_string()
    } else {
        format!("{name}.json")
    });
    if gui {
        let seconds = if mode == Editor::Observe {
            let request: Value = read_json(&folder.join("request.json"))?;
            60. + request["case"]["frames"]
                .as_f64()
                .context("missing frame count")?
                / 20.
        } else {
            900.
        };
        let deadline = Instant::now() + Duration::from_secs_f64(seconds);
        while !report.try_exists()? {
            check_error(folder)?;
            if Instant::now() > deadline {
                return Err(Blocked("Editor capture timed out".into()).into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    check_error(folder)?;
    read_json(&report)
}

pub fn check_error(folder: &Path) -> Result<()> {
    let error = folder.join("error.txt");
    if error.try_exists()? {
        return Err(Blocked(fs::read_to_string(error)?).into());
    }
    Ok(())
}
