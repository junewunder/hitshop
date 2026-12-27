//! Inspect a recorded FBX round trip without shipping any poses or meshes.
//! Both plots use the full clip's scale, so stepping doesn't move the axes.
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage};
use serde_json::Value;
use tiny_skia::{Paint, PathBuilder, PixmapMut, Stroke, Transform};

use super::label::{INK, PAPER, label};
use crate::cases::samples;

const LEFT: u32 = 98;
const RIGHT: u32 = 492;
const HEIGHT: u32 = 82;
const METRICS: [(&str, &str, u32); 2] = [
    ("position_error_cm", "Position error (cm)", 50),
    ("rotation_error_deg", "Rotation error (°)", 198),
];

pub fn rig_plots(dir: &Path, trace: &[Value]) -> Result<()> {
    let seen = samples(trace)?;
    ensure!(
        (2..=36000).contains(&seen.len()) && seen.keys().copied().eq(1..=seen.len() as u32),
        "need a complete rig trace starting at frame 1"
    );
    let x = |i: usize| LEFT as f32 + (RIGHT - LEFT) as f32 * i as f32 / (seen.len() - 1) as f32;
    let mut plot = RgbaImage::from_pixel(512, 320, PAPER);
    for (field, title, top) in METRICS {
        let values = seen
            .values()
            .map(|r| {
                r[field]
                    .as_f64()
                    .filter(|v| *v >= 0.)
                    .with_context(|| format!("missing or invalid {field}"))
            })
            .collect::<Result<Vec<_>>>()?;
        let high = values.iter().copied().fold(0., f64::max);
        let bottom = top + HEIGHT;
        label(&mut plot, [12, top - 16, 310], title, 31., INK, false);
        for (y, value) in [(top, format!("{high:.5}")), (bottom, "0".into())] {
            for col in LEFT..=RIGHT {
                plot.put_pixel(col, y, Rgba([190, 190, 190, 255]));
            }
            label(&mut plot, [0, y + 7, LEFT - 10], &value, 22., INK, true);
        }
        let mut path = PathBuilder::new();
        for (i, value) in values.iter().enumerate() {
            let frac = if high > 0. { value / high } else { 0. };
            let y = bottom as f32 - frac as f32 * HEIGHT as f32;
            if i == 0 {
                path.move_to(x(i), y);
            } else {
                path.line_to(x(i), y);
            }
        }
        let mut ink = Paint::default();
        ink.set_color_rgba8(0, 0, 0, 255);
        PixmapMut::from_bytes(&mut plot, 512, 320)
            .context("invalid plot")?
            .stroke_path(
                &path.finish().context("invalid plot line")?,
                &ink,
                &Stroke {
                    width: 2.,
                    ..Default::default()
                },
                Transform::identity(),
                None,
            );
    }
    label(&mut plot, [LEFT, 309, 100], "F1", 26., INK, false);
    label(
        &mut plot,
        [RIGHT - 110, 309, 110],
        &format!("F{}", seen.len()),
        26.,
        INK,
        true,
    );
    fs::create_dir_all(dir)?;
    for (i, (&frame, row)) in seen.iter().enumerate() {
        let mut tile = plot.clone();
        let col = x(i).round() as u32;
        for (field, _, top) in METRICS {
            let current = row[field].as_f64().context("invalid measurement")?;
            label(
                &mut tile,
                [325, top - 16, RIGHT - 325],
                &format!("{current:.5}"),
                31.,
                INK,
                true,
            );
            for y in top - 4..=top + HEIGHT + 4 {
                for x in col - 1..=col + 1 {
                    tile.put_pixel(x, y, Rgba([0, 92, 184, 255]));
                }
            }
        }
        tile.save(dir.join(format!("{frame:03}.png")))?;
    }
    Ok(())
}
