//! Compile a case for the Workshop CPU input hook. The Kit decides which
//! move starts and which inputs are buffered. No move or window is forced.
use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use walkdir::WalkDir;

use crate::cases::Case;
use crate::files::{Blocked, digest, direct, hash, relative};
use crate::host::Config;
use crate::workspace::Workspace;

#[derive(clap::Args, Debug, Default, Deserialize, Serialize)]
pub struct Stills {
    /// Save native Kit screenshots and a strip of up to six case frames.
    #[arg(long, value_delimiter = ',')]
    pub frames: Vec<u32>,
    /// Include the Kit's attack hitboxes in the screenshots.
    #[arg(long, requires = "frames")]
    pub hitboxes: bool,
    /// Include the Kit's character hurtboxes in the screenshots.
    #[arg(long, requires = "frames")]
    pub hurtboxes: bool,
}

impl Stills {
    pub fn validate(&self, frames: u32) -> Result<()> {
        ensure!(
            self.frames.len() <= 6
                && self.frames.windows(2).all(|pair| pair[0] < pair[1])
                && self.frames.iter().all(|id| (1..=frames).contains(id)),
            "choose up to six case frames in increasing order"
        );
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Player {
    data: String,
    palette: String,
}

// Measured default TASMaster pad input after the stick dead zone, in 127ths.
// The two half-stick positions are asymmetric. Refuse uncalibrated positions.
fn axis(value: f64) -> Result<i32> {
    const STEPS: [i32; 21] = [
        0, 0, 0, 0, 0, 8, 16, 23, 32, 39, 48, 56, 63, 72, 80, 87, 96, 103, 111, 120, 127,
    ];
    let step = value * 20.;
    ensure!(
        (step - step.round()).abs() < 1e-8 && value.abs() <= 1.,
        "playback requires stick values in 0.05 steps"
    );
    Ok(match step.round() as i32 {
        -10 => -47,
        n => n.signum() * STEPS[n.unsigned_abs() as usize],
    })
}

fn action(name: &str) -> Result<&'static str> {
    Ok(match crate::tas::button(name)? {
        "A" => "ATTACK",
        "B" => "STRONG",
        "Y" => "JUMP",
        "X" => "SPECIAL",
        "RB" => "GRAB",
        "LB" => "PARRY",
        "LT" => "SHIELD",
        _ => unreachable!(),
    })
}

fn cards(case: &Case, player: usize) -> Result<Vec<Value>> {
    let mut cards = Vec::new();
    for input in case.input.iter().filter(|i| i.player as usize == player) {
        let buttons = input
            .buttons
            .iter()
            .map(|name| action(name))
            .collect::<Result<Vec<_>>>()?;
        ensure!(!buttons.is_empty() || input.stick.is_some(), "empty input");
        let stick = match input.stick {
            Some([x, y]) => Some([axis(x)?, axis(y)?]),
            None => None,
        };
        cards.push(json!({
            "first":input.frame, "last":input.frame + (input.hold - 1),
            "buttons":buttons, "stick":stick
        }));
    }
    Ok(cards)
}

fn build(dir: &Path) -> Result<String> {
    let mut files = BTreeMap::new();
    for name in ["Scripts", "UnrealAssets"] {
        let root = direct(dir, Path::new(name))?;
        for entry in WalkDir::new(root) {
            let entry = entry?;
            ensure!(
                !entry.path_is_symlink(),
                "use an unpacked test copy without links"
            );
            if entry.file_type().is_file() {
                files.insert(relative(dir, entry.path()), digest(entry.path())?);
            }
        }
    }
    Ok(hash(&serde_json::to_vec(&files)?))
}

pub fn plan(ws: &Workspace, owner: &str, case: &Case, cfg: &Config) -> Result<Value> {
    ensure!(
        case.players.first().is_some_and(|p| p == owner),
        "the first player must own the case"
    );
    ensure!(
        case.raw.get("facing").is_none() && case.raw.get("seed").is_none(),
        "the Workshop player uses the Training Room defaults for facing and seed"
    );
    let kit = cfg.kit.as_ref().ok_or_else(|| {
        Blocked("Set kit in .local/config.toml to your test copy of the Mod Kit".into())
    })?;
    let root = ws.root.join(kit).join("Project/Content/ModContent");
    let mut players = Vec::new();
    let mut builds = BTreeMap::new();
    for (index, name) in case.players.iter().enumerate() {
        ensure!(
            name == owner || ws.get(owner)?.depends.contains(name),
            "include {name} in {owner}'s depends"
        );
        let character = ws.get(name)?;
        let player = character
            .play
            .as_ref()
            .with_context(|| format!("set [play] in {name}/character.toml"))?;
        let id = character.workshop_id().context("set a Workshop mod ID")?;
        ensure!(
            player
                .data
                .starts_with(&format!("/Game/ModContent/{id}/UnrealAssets/"))
                && player
                    .data
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_/".contains(&b))
                && player.palette.starts_with(&format!("Mod_{id}_"))
                && player
                    .palette
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "invalid character data or palette for {name}"
        );
        let cards = cards(case, index + 1)?;
        if !builds.contains_key(&id) {
            let dir = direct(&root, Path::new(&id)).map_err(|_| {
                Blocked(format!("Install {name} in the test Kit's ModContent/{id}"))
            })?;
            builds.insert(id.clone(), build(&dir)?);
        }
        players.push(json!({"mod":id,"data":player.data,"palette":player.palette,"cards":cards}));
    }
    Ok(json!({"players":players,"build":hash(&serde_json::to_vec(&builds)?),"origin":241}))
}
