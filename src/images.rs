//! Compare decoded pixels, including RGB underneath zero alpha. Never resample
//! the evidence. Only the contact sheet gets thumbnails.
mod effect;
mod highlight;
mod hitbox;
pub(crate) mod label;
pub use highlight::highlight;
mod rig;
pub use rig::rig_plots;
mod sheet;
pub use effect::{Effect, visibility};

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ImageEncoder, ImageFormat, Rgba, RgbaImage};
use serde_json::{Value, json};
use tempfile::NamedTempFile;

use crate::cases::samples;
use crate::files::{digest, direct, hash, relative, stem, text, write};
use crate::host;

/// Only numbered frames belonging to the selected character can become
/// evidence in a targeted job. Explicit comparisons can still use any folder.
pub fn evidence(base: &Path, kind: &str, action: &str) -> Result<PathBuf> {
    let rel = Path::new(kind).join(action);
    let path = base.join(&rel);
    if path.try_exists()? {
        direct(base, &rel)?;
        for entry in fs::read_dir(&path)? {
            let name = entry?.file_name();
            if Path::new(&name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
            {
                direct(&path, Path::new(&name))?;
            }
        }
    }
    Ok(path)
}

fn frames(root: &Path) -> Result<BTreeMap<u32, PathBuf>> {
    let mut frames = BTreeMap::new();
    for item in fs::read_dir(root)
        .with_context(|| format!("no numbered PNG files in {}", root.display()))?
    {
        let path = item?.path();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
            || path.file_name().is_some_and(|n| n == "background.png")
        {
            continue;
        }
        let name = stem(&path)?;
        let digits = &name[name.trim_end_matches(|c: char| c.is_ascii_digit()).len()..];
        let frame = digits
            .parse()
            .with_context(|| format!("{}: end filenames with a frame number", path.display()))?;
        ensure!(
            frames.insert(frame, path).is_none(),
            "duplicate frame {frame}"
        );
    }
    ensure!(
        !frames.is_empty(),
        "no numbered PNG files in {}",
        root.display()
    );
    Ok(frames)
}

fn rgba(path: &Path) -> Result<(RgbaImage, String)> {
    let bytes = fs::read(path)?;
    let im = image::load_from_memory_with_format(&bytes, ImageFormat::Png)
        .with_context(|| path.display().to_string())?
        .into_rgba8();
    Ok((im, hash(&bytes)))
}

pub fn encode(image: &RgbaImage) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    PngEncoder::new_with_quality(&mut buf, CompressionType::Best, FilterType::Adaptive)
        .write_image(
            image,
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgba8,
        )?;
    Ok(buf)
}

fn embed(image: &RgbaImage, out: &mut impl Write) -> Result<()> {
    write!(
        out,
        "\"data:image/png;base64,{}\"",
        STANDARD.encode(encode(image)?)
    )?;
    Ok(())
}

#[derive(Default)]
struct Difference {
    changed: u64,
    bounds: Option<[u32; 4]>,
    pixels: RgbaImage,
}

fn delta(a: &RgbaImage, b: &RgbaImage) -> Result<Difference> {
    ensure!(
        a.dimensions() == b.dimensions(),
        "image dimensions differ: {:?} vs {:?}",
        a.dimensions(),
        b.dimensions()
    );
    let (w, h) = a.dimensions();
    let mut bounds = [w, h, 0, 0];
    let mut changed = 0;
    let mut pixels = RgbaImage::new(w, h);
    for ((x, y, pixel), (left, right)) in pixels
        .enumerate_pixels_mut()
        .zip(a.pixels().zip(b.pixels()))
    {
        let v = (0..4)
            .map(|c| left[c].abs_diff(right[c]))
            .max()
            .unwrap_or(0);
        if v != 0 {
            changed += 1;
            bounds[0] = bounds[0].min(x);
            bounds[1] = bounds[1].min(y);
            bounds[2] = bounds[2].max(x + 1);
            bounds[3] = bounds[3].max(y + 1);
        }
        *pixel = Rgba([
            v,
            (f64::from(v) * 0.46) as u8,
            (f64::from(v) * 0.24) as u8,
            255,
        ]);
    }
    Ok(Difference {
        changed,
        bounds: (changed > 0).then_some(bounds),
        pixels,
    })
}

pub struct Comparison<'a> {
    pub title: &'a str,
    pub trace: &'a [Value],
    pub verdict: Option<&'a Value>,
    pub layer: Option<&'a Path>,
    pub single: bool,
}

impl Default for Comparison<'_> {
    fn default() -> Self {
        Self {
            title: "Frame comparison",
            trace: &[],
            verdict: None,
            layer: None,
            single: false,
        }
    }
}

impl Comparison<'_> {
    pub fn render(&self, before: &Path, after: &Path, out: &Path) -> Result<Value> {
        let a = frames(before)?;
        let b = frames(after)?;
        let fx = self.layer.map(frames).transpose()?;
        if let Some(layer) = &fx {
            ensure!(layer.keys().eq(b.keys()), "unpaired isolated layer");
        }
        ensure!(
            a.keys().eq(b.keys()),
            "unpaired frames {:?}",
            a.keys()
                .filter(|f| !b.contains_key(f))
                .chain(b.keys().filter(|f| !a.contains_key(f)))
                .collect::<Vec<_>>()
        );
        let seen = samples(self.trace)?;
        let mut first_change = None;
        let mut size = None;
        let mut rows = Vec::new();
        let mut sheet = sheet::Sheet::new();
        // Stream the large data URLs into the page one frame at a time. report.json
        // stays small and never contains encoded images.
        let (head, tail) = include_str!("viewer.html")
            .split_once("__REPORT__")
            .context("missing report marker")?;
        let mut file = NamedTempFile::new_in(out)?;
        let mut html = BufWriter::new(&mut file);
        write!(html, "{head}{{\"assets\":[")?;
        for (i, (&frame, path)) in a.iter().enumerate() {
            let (right, candidate) = rgba(&b[&frame])?;
            let pair = if self.single { None } else { Some(rgba(path)?) };
            let (left, reference) = pair
                .as_ref()
                .map_or((&right, &candidate), |(im, sha)| (im, sha));
            ensure!(
                *size.get_or_insert(left.dimensions()) == left.dimensions(),
                "frame {frame}: canvas size changed"
            );
            let diff = if self.single {
                Difference::default()
            } else {
                delta(left, &right)?
            };
            if diff.changed > 0 {
                first_change.get_or_insert(frame);
            }
            let mut row = json!({"frame":frame,"changed":diff.changed,"bounds":diff.bounds,
                "reference":reference, "candidate":candidate, "sample":seen.get(&frame)});
            if i > 0 {
                html.write_all(b",")?;
            }
            html.write_all(b"[")?;
            if self.single {
                html.write_all(b"null")?;
            } else {
                embed(left, &mut html)?;
            }
            html.write_all(b",")?;
            embed(&right, &mut html)?;
            html.write_all(b",")?;
            if self.single {
                html.write_all(b"null")?;
            } else {
                embed(&diff.pixels, &mut html)?;
            }
            if let Some(layer) = &fx {
                let (effect, sha) = rgba(&layer[&frame])?;
                ensure!(
                    effect.dimensions() == left.dimensions(),
                    "isolated layer has different canvas size"
                );
                row["isolated"] = json!(sha);
                html.write_all(b",")?;
                embed(&effect, &mut html)?;
            }
            if let Some(mask) = hitbox::overlay(&row["sample"], right.dimensions())
                .with_context(|| format!("hitboxes on frame {frame}"))?
            {
                if fx.is_none() {
                    html.write_all(b",null")?;
                }
                html.write_all(b",")?;
                embed(&mask, &mut html)?;
            }
            html.write_all(b"]")?;
            rows.push(row);
            sheet.add(&right, frame, (!self.single).then_some(diff.changed));
            if (i + 1) % 24 == 0 || i + 1 == a.len() {
                sheet.save(out, i / 24 + 1)?;
            }
        }
        let gaps: Vec<_> = a
            .keys()
            .zip(a.keys().skip(1))
            .filter(|(x, y)| **y - **x != 1)
            .collect();
        let alignment = if seen.is_empty() {
            "image only"
        } else if b.keys().all(|id| seen.contains_key(id)) {
            "paired by frame ID"
        } else {
            "partial trace"
        };
        let report = json!({"title":self.title, "size":size, "frames":rows, "first_change":first_change,
            "verdict":self.verdict, "single":self.single,"layer":fx.is_some(),"alignment":alignment,"gaps":gaps});
        let escaped = serde_json::to_string(&report)?.replace('<', "\\u003c");
        write!(html, "],{}{tail}", &escaped[1..])?;
        html.flush()?;
        drop(html);
        file.persist(out.join("index.html"))?;
        write(&out.join("report.json"), &report)?;
        Ok(report)
    }
}

pub fn inspector(folder: &Path, data: &Value, open: bool) -> Result<Value> {
    let path = folder.join("index.html");
    ensure!(path.is_file(), "choose the inspector directory");
    let path = path.canonicalize()?;
    let frames = data["frames"]
        .as_array()
        .context("invalid inspector report")?
        .len();
    if open {
        open::that_detached(&path)?;
    }
    let mut result = json!({"status":"ready","inspector":path,"frames":frames,"first_change":data["first_change"],"verdict":data["verdict"]});
    if data["single"] == true {
        result["single"] = json!(true);
    }
    let strip = folder.join("strip.png");
    if strip.is_file() {
        result["strip"] = json!(strip.canonicalize()?);
    }
    Ok(result)
}

pub fn lossless(images: &Path, folder: &Path, root: &Path) -> Result<Value> {
    let paths = frames(images)?;
    ensure!(
        paths
            .keys()
            .zip(paths.keys().skip(1))
            .all(|(a, b)| b - a == 1),
        "lossless export needs consecutive frame numbers"
    );
    let scratch = tempfile::tempdir_in(folder)?;
    let raw = scratch.path().join("frames.raw");
    let decoded = scratch.path().join("decoded.raw");
    let movie = folder.join("clip.mkv");
    let mut writer = BufWriter::new(fs::File::create(&raw)?);
    let mut size = None;
    for path in paths.values() {
        let (im, _) = rgba(path)?;
        ensure!(
            *size.get_or_insert(im.dimensions()) == im.dimensions(),
            "canvas size changed"
        );
        writer.write_all(&im)?;
    }
    writer.flush()?;
    drop(writer);
    let (w, h) = size.context("no frames")?;
    let ffmpeg = |label, args: &[&str]| -> Result<()> {
        let cmd = ["ffmpeg", "-nostdin", "-v", "error"]
            .iter()
            .chain(args)
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        host::run(root, &cmd, folder, label)
    };
    ffmpeg(
        "encode",
        &[
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &format!("{w}x{h}"),
            "-framerate",
            "60",
            "-i",
            text(&raw)?,
            "-c:v",
            "ffv1",
            text(&movie)?,
        ],
    )?;
    ffmpeg(
        "decode",
        &[
            "-i",
            text(&movie)?,
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            text(&decoded)?,
        ],
    )?;
    let actual = digest(&decoded)?;
    ensure!(
        actual == digest(&raw)?,
        "clip decode changed a frame or its order"
    );
    Ok(
        json!({"status":"pass","path":relative(root,&movie),"frames":paths.len(),"rgba_sha256":actual}),
    )
}

#[cfg(test)]
mod tests;
