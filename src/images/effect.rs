use anyhow::{Result, ensure};
use image::Rgba;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

use super::{frames, rgba};

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Any,
    All,
    Onset,
}

fn floor() -> u8 {
    12
}
fn minimum() -> u64 {
    8
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Effect {
    pub frames: Vec<u32>,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default = "floor")]
    floor: u8,
    #[serde(default = "minimum")]
    min_pixels: u64,
    #[serde(flatten)]
    pub host: serde_json::Map<String, Value>,
}

impl Effect {
    pub fn range(&self) -> Result<(u32, u32)> {
        ensure!(
            !self.frames.is_empty() && self.frames.windows(2).all(|w| w[0] < w[1]),
            "frames must be ordered and unique"
        );
        ensure!(
            self.floor < 255 && self.min_pixels > 0,
            "bad pixel threshold"
        );
        let first = self.frames[0];
        let last = self.frames[self.frames.len() - 1];
        if self.mode == Mode::Onset {
            ensure!(first > 0, "onset requires a preceding frame");
            Ok((first - 1, last))
        } else {
            Ok((first, last))
        }
    }
}

// Compare the visible color on black. Alpha alone is not a light source.
fn channel(p: &Rgba<u8>, i: usize) -> u16 {
    (u16::from(p[i]) * u16::from(p[3]) + 127) / 255
}

pub fn visibility(root: &Path, rule: &Effect) -> Result<Value> {
    let (start, end) = rule.range()?;
    let paths = frames(root)?;
    let background = root.join("background.png");
    let control = background
        .is_file()
        .then(|| rgba(&background))
        .transpose()?;
    let mut counts = BTreeMap::new();
    for (id, path) in paths {
        let (image, _) = rgba(&path)?;
        if let Some((bg, _)) = &control {
            ensure!(
                image.dimensions() == bg.dimensions(),
                "image dimensions differ from background"
            );
        }
        let count = image
            .pixels()
            .enumerate()
            .filter(|(index, p)| {
                (0..3).any(|ch| {
                    let base = control.as_ref().map_or(0, |(bg, _)| {
                        let width = bg.width() as usize;
                        channel(
                            bg.get_pixel((index % width) as u32, (index / width) as u32),
                            ch,
                        )
                    });
                    channel(p, ch).abs_diff(base) > u16::from(rule.floor)
                })
            })
            .count() as u64;
        counts.insert(id, count);
    }
    let lit: Vec<_> = counts
        .iter()
        .filter(|(_, n)| **n >= rule.min_pixels)
        .map(|(&id, _)| id)
        .collect();
    let visible = |id: &u32| counts.get(id).is_some_and(|v| *v >= rule.min_pixels);
    let good = match rule.mode {
        Mode::Any => rule.frames.iter().any(visible),
        Mode::All => rule.frames.iter().all(visible),
        Mode::Onset => visible(&rule.frames[0]) && !visible(&start),
    };
    // A typo in the last age can span billions of absent frames. Count the
    // entire gap, but only enumerate up to one maximum-length case in a report.
    let (missing, total): (Vec<_>, u64) = if rule.mode == Mode::Onset {
        let absent = u64::from(end - start) + 1 - counts.range(start..=end).count() as u64;
        let ids = (start..=end)
            .filter(|f| !counts.contains_key(f))
            .take(36_000)
            .collect();
        (ids, absent)
    } else {
        let ids: Vec<_> = rule
            .frames
            .iter()
            .copied()
            .filter(|f| !counts.contains_key(f))
            .collect();
        let count = ids.len() as u64;
        (ids, count)
    };
    let status = if !missing.is_empty() && !(rule.mode == Mode::Any && good) {
        "blocked"
    } else if good {
        "pass"
    } else {
        "fail"
    };
    let mut result = json!({
        "status": status,
        "missing": missing,
        "first": lit.first(),
        "last": lit.last(),
        "peak": counts.values().max(),
        "next_lit": lit.iter().find(|&&f| f > end),
        "counts": counts,
    });
    if total > missing.len() as u64 {
        result["missing_count"] = json!(total);
    }
    Ok(result)
}
