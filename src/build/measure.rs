//! Compare raw host samples in Rust. Blender supplies world positions and
//! rotations, the Kit supplies world positions in its own coordinate system.
use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::files::{read_json, write};

type Point = [f64; 3];
type Quaternion = [f64; 4];
type Pose = BTreeMap<String, (Point, Quaternion)>;
type Positions = BTreeMap<String, Point>;
type Worst = (f64, String, usize);

#[derive(Deserialize)]
struct Source {
    blender: String,
    fps: f64,
    scale: f64,
    roots: Vec<String>,
    weights: BTreeMap<String, usize>,
    poses: Vec<Pose>,
}

#[derive(Deserialize)]
struct Reimport {
    skins: Vec<String>,
    poses: Vec<Pose>,
}

#[derive(Deserialize)]
struct Rig {
    positions: Vec<Positions>,
    frames: usize,
    bones: Vec<String>,
}

#[derive(Deserialize)]
struct Kit {
    samples: Vec<Positions>,
    intervals: usize,
    seconds: f64,
    bones: Vec<String>,
}

fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

// A quaternion and its negative describe the same orientation. Normalize to
// avoid spuriously measuring rounding in a host's single-precision samples.
fn degrees(a: Quaternion, b: Quaternion) -> Result<f64> {
    let dot = |x: Quaternion, y: Quaternion| x.iter().zip(y).map(|(a, b)| a * b).sum::<f64>();
    let length = (dot(a, a) * dot(b, b)).sqrt();
    ensure!(
        length.is_finite() && length > 0.,
        "invalid bone orientation"
    );
    Ok(2. * (dot(a, b).abs() / length).min(1.).acos().to_degrees())
}

fn note(worst: &mut Worst, error: f64, bone: &str, frame: usize) {
    if (error, bone, frame) > (worst.0, worst.1.as_str(), worst.2) {
        *worst = (error, bone.to_owned(), frame);
    }
}

pub fn blender(folder: &Path, cfg: &super::RigConfig) -> Result<Value> {
    let source: Source = read_json(&folder.join("source.json"))?;
    ensure!(
        !source.weights.is_empty() && source.roots.len() == 1,
        "Need skinned meshes and one root"
    );
    for (mesh, count) in source.weights {
        ensure!(count == 0, "Unweighted vertices on {mesh}: {count}");
    }
    ensure!(
        (source.fps - 60.).abs() <= 0.00000006,
        "Source must be sampled at 60 Hz"
    );
    ensure!(source.poses.len() >= 2, "Need at least two action samples");
    let bones: Vec<_> = source.poses[0].keys().collect();
    ensure!(!bones.is_empty(), "No bones in source rig");
    for bone in &cfg.required {
        ensure!(
            source.poses[0].contains_key(bone),
            "Missing required bone {bone}"
        );
    }
    let clip: Reimport = read_json(&folder.join("reimport.json"))?;
    ensure!(!clip.skins.is_empty(), "FBX lost skin binding");
    ensure!(
        source.poses.len() == clip.poses.len(),
        "Changed clip length: {} samples, expected {}",
        clip.poses.len(),
        source.poses.len()
    );
    let mut worst = Worst::default();
    let mut rotation = Worst::default();
    let mut positions = Vec::new();
    let mut trace = Vec::new();
    for (frame, (original, imported)) in source.poses.iter().zip(&clip.poses).enumerate() {
        ensure!(
            original.keys().eq(bones.iter().copied()) && original.keys().eq(imported.keys()),
            "Bone names changed at frame {}",
            frame + 1
        );
        let mut row = Positions::new();
        let (mut position_error, mut rotation_error) = (0_f64, 0_f64);
        for (bone, &(point, quat)) in original {
            let (other, q) = imported[bone];
            let cm = point.map(|v| v * source.scale);
            let (offset, turn) = (distance(cm, other), degrees(quat, q)?);
            note(&mut worst, offset, bone, frame + 1);
            note(&mut rotation, turn, bone, frame + 1);
            position_error = position_error.max(offset);
            rotation_error = rotation_error.max(turn);
            row.insert(bone.clone(), cm);
        }
        // Share a regression trace without publishing any pose, bone or mesh data.
        trace.push(json!({"frame":frame+1, "clip_frame":frame,
            "position_error_cm": position_error, "rotation_error_deg": rotation_error}));
        positions.push(row);
    }
    write(&folder.join("trace.json"), &trace)?;
    let report = json!({"positions":positions,"frames":positions.len(),"fps":60,"bones":bones,
        "worst_cm":worst,"worst_degrees":rotation,"blender":source.blender});
    write(&folder.join("rig.json"), &report)?;
    ensure!(
        worst.0 <= cfg.cm,
        "{} moved by {:.5} cm at frame {} (limit {} cm). Read {}/rig.json",
        worst.1,
        worst.0,
        worst.2,
        cfg.cm,
        folder.display()
    );
    ensure!(
        rotation.0 <= cfg.degrees,
        "{} turned by {:.5} degrees at frame {} (limit {}). Read {}/rig.json",
        rotation.1,
        rotation.0,
        rotation.2,
        cfg.degrees,
        folder.display()
    );
    Ok(report)
}

pub fn kit(rig: &Value, mut data: Value) -> Result<Value> {
    let rig: Rig = serde_json::from_value(rig.clone()).context("invalid rig.json")?;
    let got: Kit = serde_json::from_value(data.clone()).context("invalid kit.json")?;
    ensure!(
        rig.frames >= 2 && rig.positions.len() == rig.frames && !rig.bones.is_empty(),
        "incomplete rig samples"
    );
    let mut errors = Vec::new();
    if rig.bones.iter().any(|name| !got.bones.contains(name)) {
        errors.push("missing bones");
    }
    if got.intervals != rig.frames - 1
        || (got.seconds * 60. - got.intervals as f64).abs() > 0.01
        || got.samples.len() != rig.frames
    {
        errors.push("clip duration or sample rate changed");
    }
    let mut worst = Worst::default();
    for (i, (expected, actual)) in rig.positions.iter().zip(&got.samples).enumerate() {
        for bone in &rig.bones {
            let (Some(&start), Some(&end)) = (rig.positions[0].get(bone), expected.get(bone))
            else {
                anyhow::bail!("missing Blender sample for {bone} at frame {}", i + 1);
            };
            let (Some(&origin), Some(&p)) = (got.samples[0].get(bone), actual.get(bone)) else {
                if !errors.contains(&"missing bones") {
                    errors.push("missing bones");
                }
                continue;
            };
            note(
                &mut worst,
                (distance(start, end) - distance(origin, p)).abs(),
                bone,
                i + 1,
            );
        }
    }
    if worst.0 > 0.1 {
        errors.push("joint displacement changed");
    }
    data["worst_cm"] = json!(worst);
    data["status"] = json!(if errors.is_empty() { "pass" } else { "fail" });
    data["errors"] = json!(errors);
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quaternion_sign_and_normalization() {
        assert_eq!(degrees([1., 0., 0., 0.], [-2., 0., 0., 0.]).unwrap(), 0.);
        assert_eq!(degrees([1., 0., 0., 0.], [0., 1., 0., 0.]).unwrap(), 180.);
        assert!(degrees([0.; 4], [1.; 4]).is_err());
    }
}
