use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

type Face = (usize, Vec<[f32; 3]>);

fn depth(face: &Face) -> f32 {
    face.1.iter().map(|point| point[1]).sum::<f32>() / face.1.len().max(1) as f32
}

pub fn render(folder: &Path) -> Result<()> {
    let path = folder.join("preview.jsonl");
    let mut shots = Vec::<Vec<Face>>::new();
    for line in BufReader::new(File::open(&path)?).lines() {
        shots.push(serde_json::from_str(&line?)?);
    }
    ensure!(
        (1..=3).contains(&shots.len()),
        "expected one to three rig projections"
    );
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    for (_, face) in shots.iter().flatten() {
        for &[x, _, z] in face {
            min[0] = min[0].min(x);
            max[0] = max[0].max(x);
            min[1] = min[1].min(z);
            max[1] = max[1].max(z);
        }
    }
    ensure!(min[0].is_finite(), "empty projection");
    let scale = (280. / (max[0] - min[0]).max(0.001)).min(240. / (max[1] - min[1]).max(0.001));
    let mut canvas = Pixmap::new(320 * shots.len() as u32, 280).context("preview canvas")?;
    canvas.fill(Color::from_rgba8(19, 24, 31, 255));
    let mut outline = Paint::default();
    outline.set_color_rgba8(23, 37, 45, 255);
    let colors = [
        [186, 247, 116],
        [153, 169, 189],
        [249, 193, 93],
        [179, 154, 255],
    ];
    for (index, shot) in shots.iter_mut().enumerate() {
        shot.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
        for (i, face) in shot {
            let mut polygon = PathBuilder::new();
            for (j, &[x, _, z]) in face.iter().enumerate() {
                let x = (index * 320 + 20) as f32 + (x - min[0]) * scale;
                let y = 260. - (z - min[1]) * scale;
                if j == 0 {
                    polygon.move_to(x, y);
                } else {
                    polygon.line_to(x, y);
                }
            }
            polygon.close();
            let Some(path) = polygon.finish() else {
                continue;
            };
            let [r, g, b] = colors[*i % colors.len()];
            let mut fill = Paint::default();
            fill.set_color_rgba8(r, g, b, 255);
            if path.bounds().width() > 0. && path.bounds().height() > 0. {
                canvas.fill_path(&path, &fill, FillRule::Winding, Transform::identity(), None);
            }
            canvas.stroke_path(
                &path,
                &outline,
                &Stroke::default(),
                Transform::identity(),
                None,
            );
        }
    }
    let (width, height) = (canvas.width(), canvas.height());
    image::save_buffer(
        folder.join("preview.png"),
        canvas.data(),
        width,
        height,
        image::ColorType::Rgba8,
    )?;
    std::fs::remove_file(path)?;
    Ok(())
}
