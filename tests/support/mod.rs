//! Run the actual binary in a private fork. Do not inherit a developer's
//! WFactory state, live runner, git index, or Mod Kit configuration.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use tempfile::TempDir;

pub struct Fork(pub TempDir);

#[allow(
    dead_code,
    reason = "each integration suite uses a different subset of the fork helpers"
)]
impl Fork {
    pub fn empty() -> Self {
        let fork = Self(tempfile::tempdir().unwrap());
        fs::create_dir_all(fork.path(".local/admission")).unwrap();
        fork
    }

    pub fn rig(&self, action: &str) {
        self.write(
            "shared/jab.toml",
            format!("source='shared/source.blend'\narmature='Armature'\naction='{action}'\nrequired=['Base','Hand']"),
        );
    }

    pub fn new() -> Self {
        let fork = Self::empty();
        fork.write("shared/source.blend", "test input");
        fork.rig("Jab");
        fork.write(
            "characters/alpha/character.toml",
            "id='alpha'\nshared=['jab.toml']\nrig='jab.toml'\narticles=[]\nclips=1",
        );
        fork.write(
            "characters/alpha/cases/jab.toml",
            r#"frames = 16
[[input]]
frame = 1
buttons = ["attack"]
[[expect]]
frame = 1
state = "jab"
hit = false
[[expect]]
frame = 8
hit = true
[[expect]]
frame = 11
hit = false"#,
        );
        let trace:Vec<_>=(1..=16).map(|f|json!({"frame":f,"state":"jab","hit":(8..=10).contains(&f),"effect":f==8,"clip_frame":f})).collect();
        fork.write(
            "characters/alpha/traces/jab.json",
            serde_json::to_vec(&trace).unwrap(),
        );
        fork.write(
            "characters/alpha/effects/spark.toml",
            "frames=[8,9,10]\nmode='onset'\nmin_pixels=32",
        );
        fork
    }

    pub fn frames(&self) {
        for kind in ["references", "captures"] {
            let dir = self.path(format!("characters/alpha/{kind}/jab"));
            fs::create_dir_all(&dir).unwrap();
            for i in 1..=16 {
                image::RgbaImage::new(8, 8)
                    .save(dir.join(format!("{i:03}.png")))
                    .unwrap();
            }
        }
    }

    pub fn path(&self, rel: impl AsRef<Path>) -> PathBuf {
        self.0.path().join(rel)
    }

    pub fn write(&self, path: &str, data: impl AsRef<[u8]>) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    pub fn json(&self, path: &str) -> Value {
        serde_json::from_slice(&fs::read(self.path(path)).unwrap()).unwrap()
    }

    pub fn copy(&self, source: &str, dest: &str) {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(source);
        for entry in walkdir::WalkDir::new(&source) {
            let entry = entry.unwrap();
            if !entry.file_type().is_file() {
                continue;
            }
            let path = self
                .path(dest)
                .join(entry.path().strip_prefix(&source).unwrap());
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::copy(entry.path(), path).unwrap();
        }
    }

    pub fn command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_hitshop"));
        cmd.current_dir(self.0.path())
            .env("XDG_CONFIG_HOME", self.path(".local/config"))
            .env("WF_ADMISSION_DIR", self.path(".local/admission"))
            .env("WF_STATE_DIR", self.path(".wf"));
        for name in [
            "WF_UNIT",
            "WF_EFFECT",
            "WF_ATTEMPT",
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
        ] {
            cmd.env_remove(name);
        }
        cmd
    }

    pub fn run(&self, code: i32, args: &[&str]) -> Value {
        let out = self.command().arg("--json").args(args).output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            out.status.code(),
            Some(code),
            "{args:?}: {stderr}\n{stdout}"
        );
        serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|e| panic!("{args:?}: {e}: {stderr}\n{stdout}"))
    }

    pub fn git(&self, args: &[&str]) {
        let result = Command::new("git")
            .current_dir(self.0.path())
            .args([
                "-c",
                "user.name=Hitshop Tests",
                "-c",
                "user.email=tests@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
}
