//! A selected set of frames for sharing. Draw on a separate canvas so
//! annotations cannot affect the evidence or its pixel measurements.
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage, imageops};
use serde_json::Value;

use super::label::{ACTIVE, INK, PAPER, label};
use super::{encode, frames, rgba};
use crate::cases::samples;

const W: u32 = 512;
const H: u32 = 320;
const GAP: u32 = 20;
const PAD: u32 = 20;
const HEADER: u32 = 144;

pub fn highlight(
    out: &Path,
    dir: &Path,
    title: &str,
    trace: &[Value],
    ids: &[u32],
    boxes: bool,
) -> Result<()> {
    ensure!(
        (1..=6).contains(&ids.len()) && ids.windows(2).all(|w| w[0] < w[1]),
        "select one to six frames in increasing order"
    );
    let paths = frames(dir)?;
    let seen = samples(trace)?;
    let width = 2 * PAD + ids.len() as u32 * (W + GAP) - GAP;
    let mut page = RgbaImage::from_pixel(width, HEADER + H + PAD, PAPER);
    let scale_label = ids.len() > 1
        && ids
            .iter()
            .all(|id| seen.get(id).is_some_and(|row| row["grid_cm"] == 100));
    let reserve = if scale_label { 380 } else { 0 };
    label(
        &mut page,
        [PAD, 50, width - 2 * PAD - reserve],
        title,
        50.,
        INK,
        false,
    );
    if scale_label {
        label(
            &mut page,
            [width - PAD - reserve, 50, reserve],
            "1 square = 100 cm",
            39.,
            INK,
            true,
        );
    }
    for (idx, id) in ids.iter().enumerate() {
        let src = paths
            .get(id)
            .with_context(|| format!("missing PNG for frame {id}"))?;
        let (mut im, _) = rgba(src)?;
        let row = seen.get(id).copied().unwrap_or(&Value::Null);
        let x = PAD + idx as u32 * (W + GAP);
        let active = row["hit"].as_bool() == Some(true);
        let window = row["window"]
            .as_str()
            .or_else(|| row["state"].as_str())
            .unwrap_or("");
        let phase = if let Some(opponent) = row["p2.state"].as_str() {
            format!("P2 {opponent}")
        } else if let (Some(attack), Some(window)) =
            (row["attack"].as_str(), row["window"].as_u64())
        {
            format!("{attack} · Window {window}")
        } else if active && !window.eq_ignore_ascii_case("active") {
            if window.is_empty() {
                "Active".to_owned()
            } else {
                format!("{window} · Active")
            }
        } else {
            window.to_owned()
        };
        let line = if active {
            ACTIVE
        } else {
            Rgba([205, 205, 205, 255])
        };
        for y in 72..78 {
            for col in x..x + W {
                page.put_pixel(col, y, line);
            }
        }
        let frame = format!("F{id}");
        let space = 27 * frame.len() as u32;
        label(&mut page, [x, 124, space], &frame, 45., INK, false);
        label(
            &mut page,
            [x + space + 12, 124, W - space - 12],
            &phase,
            41.,
            if active { ACTIVE } else { INK },
            false,
        );
        if boxes {
            ensure!(
                row["hitboxes"].is_array(),
                "no hitboxes field on frame {id}"
            );
            if let Some(mask) = super::hitbox::overlay(row, im.dimensions())? {
                imageops::overlay(&mut im, &mask, 0, 0);
            }
        }
        let scale = (W as f64 / im.width() as f64).min(H as f64 / im.height() as f64);
        let w = ((im.width() as f64 * scale).round() as u32).clamp(1, W);
        let h = ((im.height() as f64 * scale).round() as u32).clamp(1, H);
        let tile = if im.dimensions() == (w, h) {
            im
        } else {
            imageops::resize(&im, w, h, imageops::FilterType::Triangle)
        };
        let left = x + (W - w) / 2;
        let top = HEADER + (H - h) / 2;
        imageops::overlay(&mut page, &tile, left.into(), top.into());
    }
    fs::write(out.join("strip.png"), encode(&page)?)?;
    Ok(())
}
