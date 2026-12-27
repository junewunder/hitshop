//! Read an attack's straight-through windows and isolated poses. This is an
//! asset inspection, independent of input playback, collisions and hitpause.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cases::Case;
use crate::files::{direct, output, read_json, relative, stem, write};
use crate::host::{self, Editor};
use crate::images::{self, Comparison};
use crate::workspace::{Target, Workspace};

const WIDTH: u32 = 512;
const HEIGHT: u32 = 320;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    attack: String,
    width_cm: f64,
    center_cm: [f64; 2],
    mesh: Option<String>,
    slot: Option<String>,
    layer_mesh: Option<String>,
    layer_animation: Option<String>,
    flipbook: Option<String>,
    scale: Option<f64>,
}

impl Setup {
    fn request(&self, frames: u32) -> Result<Value> {
        let sprite = self.flipbook.is_some();
        ensure!(
            sprite != self.mesh.is_some() && sprite == self.scale.is_some(),
            "choose a mesh or a flipbook with scale"
        );
        ensure!(
            self.layer_mesh.is_some() == self.layer_animation.is_some()
                && !(sprite && (self.layer_mesh.is_some() || self.slot.is_some())),
            "a layer needs a mesh and an animation on a skeletal preview"
        );
        let slot = self.slot.as_deref().unwrap_or("grounded_animation");
        ensure!(
            matches!(slot, "grounded_animation" | "aerial_animation"),
            "invalid animation slot"
        );
        ensure!(
            self.width_cm.is_finite()
                && self.width_cm > 0.
                && self.center_cm.iter().all(|v| v.is_finite())
                && self.scale.is_none_or(|n| n.is_finite() && n > 0.),
            "invalid pose camera or scale"
        );
        ensure!((1..=601).contains(&frames), "preview at most 601 frames");
        let mut request = serde_json::to_value(self)?;
        request["kind"] = json!("pose");
        request["slot"] = json!(slot);
        request["first_frame"] = json!(0);
        request["last_frame"] = json!(frames - 1);
        Ok(request)
    }

    fn project(&self, [x, z]: [f64; 2]) -> [f64; 2] {
        let scale = f64::from(WIDTH) / self.width_cm;
        [
            f64::from(WIDTH) / 2. + (x - self.center_cm[0]) * scale,
            f64::from(HEIGHT) / 2. - (z - self.center_cm[1]) * scale,
        ]
    }
}

#[derive(Deserialize)]
struct Readback {
    clip: String,
    frames: Option<u32>,
    seconds: Option<f64>,
    windows: Vec<Window>,
    shapes: Vec<Shape>,
    positions: BTreeMap<u32, BTreeMap<String, [f64; 2]>>,
}

#[derive(Deserialize)]
struct Window {
    key: String,
    next: String,
    length: u32,
    start: u32,
    span: u32,
    boxes: Vec<Interval>,
}

#[derive(Deserialize)]
struct Interval {
    name: String,
    start: u32,
    length: u32,
}

#[derive(Deserialize)]
struct Shape {
    name: String,
    radius: f64,
    hit_response: String,
    interpolation: String,
    current_frame: bool,
    special_effect: String,
    projectile_interaction: String,
    bone: String,
    offset_bone: String,
    offset: [f64; 3],
}

impl Readback {
    fn volume(&self, setup: &Setup, name: &str, age: u32, first: bool) -> Result<Value> {
        let mut shapes = self.shapes.iter().filter(|s| s.name == name);
        let shape = shapes
            .next()
            .with_context(|| format!("missing hitbox {name}"))?;
        ensure!(
            shapes.next().is_none() && shape.radius > 0.,
            "ambiguous or invalid hitbox {name}"
        );
        ensure!(
            shape.offset_bone == "None",
            "unsupported offset bone on {name}"
        );
        ensure!(
            matches!(shape.interpolation.as_str(), "NONE" | "AUTO"),
            "unsupported manual interpolation on {name}"
        );
        let position = |at: u32| -> Result<[f64; 2]> {
            if matches!(shape.bone.as_str(), "None" | "Root") {
                return Ok([shape.offset[0], shape.offset[2]]);
            }
            ensure!(
                shape.offset == [0.; 3],
                "unsupported local offset on {name}"
            );
            self.positions
                .get(&at)
                .and_then(|p| p.get(&shape.bone))
                .copied()
                .with_context(|| format!("missing {} on clip frame {at}", shape.bone))
        };
        let location = position(age)?;
        let [x, y] = setup.project(location);
        let round = |v: f64| (v * 100.).round() / 100.;
        let mut volume = json!({"name":name,"x":round(x),"y":round(y),
            "hit_response":shape.hit_response, "special_effect":shape.special_effect,
            "projectile_interaction":shape.projectile_interaction,
            "x_cm":round(location[0]), "z_cm":round(location[1]), "radius_cm":shape.radius,
            "radius":round(shape.radius*f64::from(WIDTH)/setup.width_cm)});
        if !shape.current_frame && (!first || shape.interpolation == "AUTO") && age > 0 {
            let previous = position(age - 1)?;
            if previous != location {
                let [px, py] = setup.project(previous);
                volume["from"] = json!({"x":round(px),"y":round(py),"x_cm":round(previous[0]),"z_cm":round(previous[1])});
            }
        }
        Ok(volume)
    }

    fn trace(&self, setup: &Setup, frames: u32) -> Result<Vec<Value>> {
        if setup.mesh.is_some() {
            let n = self.frames.context("missing animation length")?;
            let seconds = self.seconds.context("missing animation duration")?;
            ensure!(
                seconds > 0. && (f64::from(n) / seconds - 60.).abs() < 0.01,
                "expected a 60 Hz clip"
            );
        }
        let mut window = self.windows.first().context("no attack windows")?;
        let mut seen = BTreeSet::new();
        let mut rows = Vec::new();
        while rows.len() < frames as usize {
            ensure!(
                seen.insert(&window.key) && window.length > 0 && window.span > 0,
                "loop or empty window"
            );
            for tick in 0..window.length {
                // Phase within a window. Do not assume one sprite per game tick.
                let index = u64::from(tick) * u64::from(window.span) / u64::from(window.length);
                let age = window
                    .start
                    .checked_add(index as u32)
                    .context("clip frame overflow")?;
                if setup.mesh.is_some() {
                    ensure!(
                        age as usize == rows.len() && window.span == window.length,
                        "skeletal previews need consecutive, unretimed windows"
                    );
                }
                let mut boxes = Vec::new();
                for interval in &window.boxes {
                    // A zero length keeps the box out for the rest of this window.
                    if tick >= interval.start
                        && (interval.length == 0 || tick - interval.start < interval.length)
                    {
                        boxes.push(self.volume(
                            setup,
                            &interval.name,
                            age,
                            tick == interval.start,
                        )?);
                    }
                }
                let mut sample = json!({"frame":rows.len()+1, "window":window.key, "clip":self.clip,
                    "grid_cm":GRID_CM,
                    "clip_frame":age, "hit":!boxes.is_empty(), "hitbox_count":boxes.len(), "hitboxes":boxes});
                if let Some(edge) = boxes
                    .iter()
                    .filter_map(|b| {
                        let end = b["x_cm"].as_f64()?;
                        Some(
                            end.max(b["from"]["x_cm"].as_f64().unwrap_or(end))
                                + b["radius_cm"].as_f64()?,
                        )
                    })
                    .reduce(f64::max)
                {
                    sample["reach_cm"] = json!((edge * 100.).round() / 100.);
                }
                rows.push(sample);
                if rows.len() == frames as usize {
                    return Ok(rows);
                }
            }
            let mut next = self.windows.iter().filter(|w| w.key == window.next);
            window = next.next().context("preview goes past the attack route")?;
            ensure!(next.next().is_none(), "ambiguous next window");
        }
        Ok(rows)
    }
}

fn setup<'a>(ws: &'a Workspace, name: &str, action: &str) -> Result<&'a Setup> {
    ws.get(name)?
        .poses
        .get(action)
        .with_context(|| format!("set [poses.{action}] in character.toml"))
}

pub fn record(ws: &Workspace, path: &Path) -> Result<Value> {
    let (name, path) = Target::Case.resolve(&ws.root, path)?;
    let action = stem(&path)?;
    let case = Case::load(&path)?;
    let mut request = setup(ws, &name, action)?.request(case.frames)?;
    request["inputs"] = json!(ws.sources(&name)?);
    let folder = output(&ws.root, &[&name, action])?;
    write(&folder.join("request.json"), &request)?;
    host::editor(&ws.root, &folder, Editor::Isolate)?;
    finish(ws, &folder, &name, action, &request)
}

pub fn finish(
    ws: &Workspace,
    folder: &Path,
    name: &str,
    action: &str,
    request: &Value,
) -> Result<Value> {
    let path = direct(&ws.root, &Target::Case.path(name, action))?;
    let case = Case::load(&path)?;
    let setup = setup(ws, name, action)?;
    let mut expected = setup.request(case.frames)?;
    expected["inputs"] = json!(ws.sources(name)?);
    ensure!(
        request == &expected,
        "pose request or character changed during capture"
    );
    let mut receipt: Value = read_json(&direct(folder, Path::new("isolate.json"))?)?;
    let readback: Readback = serde_json::from_value(receipt["preview"].take())?;
    let mut trace = readback.trace(setup, case.frames)?;
    let images = folder.join("images");
    fs::create_dir_all(&images)?;
    let layer = folder.join("isolated");
    if setup.layer_mesh.is_some() {
        fs::create_dir_all(&layer)?;
    }
    let backdrop = grid(setup);
    for row in &mut trace {
        let age = row["clip_frame"].as_u64().context("invalid clip frame")?;
        let file = format!("{:03}.png", row["frame"].as_u64().context("invalid frame")?);
        let (shot, count) = image(folder, &format!("{age:04}"), Some(&backdrop))?;
        ensure!(count > 0, "empty pose on clip frame {age}");
        fs::write(images.join(&file), images::encode(&shot)?)?;
        if setup.layer_mesh.is_some() {
            let (fx, count) = image(folder, &format!("layer-{age:04}"), None)?;
            fs::write(layer.join(&file), images::encode(&fx)?)?;
            row["visible"] = json!(count >= 8);
            row["lit_pixels"] = json!(count);
        }
    }
    write(&folder.join("trace.json"), &trace)?;
    let mut result = case.judge(&trace)?;
    result["mode"] = json!("pose");
    result["character"] = json!(name);
    result["move"] = json!(action);
    result["folder"] = json!(relative(&ws.root, folder));
    let reference = images::evidence(&ws.root.join("characters").join(name), "references", action)?;
    let single = !reference.is_dir();
    Comparison {
        title: &format!("{name} / {action}"),
        trace: &trace,
        verdict: Some(&result),
        layer: setup.layer_mesh.as_ref().map(|_| layer.as_path()),
        single,
    }
    .render(if single { &images } else { &reference }, &images, folder)?;
    write(&folder.join("result.json"), &result)?;
    Ok(result)
}

// The numbered Training Room grid, sampled at the middle of the playfield.
// Every fifth division is a major line. The stage origin is twice as thick.
const GRID_CM: u32 = 100;
fn grid(setup: &Setup) -> RgbaImage {
    let [cx, cy] = setup.project([0., 0.]);
    let step = f64::from(GRID_CM * WIDTH) / setup.width_cm;
    let distance = |v: f64, spacing: f64| (v - (v / spacing).round() * spacing).abs();
    let mut image = RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
        let dx = f64::from(x) + 0.5 - cx;
        let dy = f64::from(y) + 0.5 - cy;
        if dx.abs().min(dy.abs()) < 3. || distance(dx, step).min(distance(dy, step)) < 1.5 {
            Rgba([110, 101, 207, 255])
        } else if distance(dx, step / 5.).min(distance(dy, step / 5.)) < 0.5 {
            Rgba([51, 44, 111, 255])
        } else {
            Rgba([47, 40, 101, 255])
        }
    });
    // Keep the ruler outside the silhouette. Its zero is the actor origin,
    // even if the camera has been moved to fit an asymmetric attack.
    if step >= 48. && (0.0..f64::from(HEIGHT - 38)).contains(&cy) {
        for x in 0..WIDTH {
            let cell = ((f64::from(x) - cx) / step).round();
            if (cx + cell * step).round() == f64::from(x) && x + 45 < WIDTH {
                images::label::label(
                    &mut image,
                    [x + 7, cy.round() as u32 + 32, 38],
                    &format!("{}", cell as i64),
                    30.,
                    Rgba([168, 196, 235, 255]),
                    false,
                );
            }
        }
    }
    image
}

// SceneColor HDR, linear channels and inverse opacity. The grid belongs to
// the review image only. The isolated layer is judged over black.
fn image(folder: &Path, key: &str, backdrop: Option<&RgbaImage>) -> Result<(RgbaImage, u32)> {
    let raw = fs::read(direct(folder, Path::new(&format!("{key}.f32")))?)?;
    ensure!(
        raw.len() == (WIDTH * HEIGHT * 16) as usize,
        "invalid pose dimensions"
    );
    let mut image = backdrop
        .cloned()
        .unwrap_or_else(|| RgbaImage::from_pixel(WIDTH, HEIGHT, Rgba([0, 0, 0, 255])));
    let mut count = 0;
    for (pixel, sample) in image.pixels_mut().zip(raw.as_chunks::<16>().0) {
        let [r, g, b, inv] = std::array::from_fn(|i| {
            f32::from_le_bytes(sample[i * 4..i * 4 + 4].try_into().unwrap())
        });
        ensure!(
            [r, g, b, inv].iter().all(|v| v.is_finite()),
            "invalid pixel in {key}"
        );
        let rgb = [r, g, b].map(crate::runtime::gamma);
        count += u32::from(rgb.into_iter().max().unwrap() > 12);
        for (background, channel) in pixel.0[..3].iter_mut().zip(rgb) {
            *background =
                channel.saturating_add((f32::from(*background) * inv.clamp(0., 1.)).round() as u8);
        }
    }
    Ok((image, count))
}

#[cfg(test)]
mod tests;
