use std::path::Path;

use anyhow::Result;
use image::{Rgba, RgbaImage, imageops};

const BACK: Rgba<u8> = Rgba([20, 25, 28, 255]);
pub struct Sheet {
    page: RgbaImage,
    used: u32,
}

impl Sheet {
    pub fn new() -> Self {
        Self {
            page: RgbaImage::from_pixel(960, 1020, BACK),
            used: 0,
        }
    }

    pub fn add(&mut self, image: &RgbaImage, frame: u32, changed: u64) {
        let x = self.used % 4 * 240;
        let y = self.used / 4 * 170;
        self.used += 1;
        let scale = (232.0 / image.width() as f64)
            .min(144.0 / image.height() as f64)
            .min(1.);
        let width = ((image.width() as f64 * scale).round() as u32).max(1);
        let height = ((image.height() as f64 * scale).round() as u32).max(1);
        let tile = imageops::thumbnail(image, width, height);
        imageops::overlay(
            &mut self.page,
            &tile,
            (x + 120 - width / 2).into(),
            (y + 18).into(),
        );
        let color = if changed > 0 {
            Rgba([255, 144, 99, 255])
        } else {
            Rgba([184, 255, 195, 255])
        };
        label(
            &mut self.page,
            x + 8,
            y + 4,
            &format!("F{frame}  {changed} PX"),
            color,
        );
    }

    pub fn save(&mut self, out: &Path, index: usize) -> Result<()> {
        imageops::crop_imm(&self.page, 0, 0, 960, self.used.div_ceil(4) * 170)
            .to_image()
            .save(out.join(format!("strip-{index:03}.png")))?;
        if self.used == 24 {
            self.page.pixels_mut().for_each(|p| *p = BACK);
        }
        self.used = 0;
        Ok(())
    }
}

// Three columns per glyph, doubled for legibility without a system font.
fn label(image: &mut RgbaImage, x: u32, y: u32, text: &str, color: Rgba<u8>) {
    for (i, ch) in text.chars().enumerate() {
        let glyph = match ch {
            '0' => [7, 5, 5, 5, 7],
            '1' => [2, 6, 2, 2, 7],
            '2' => [7, 1, 7, 4, 7],
            '3' => [7, 1, 7, 1, 7],
            '4' => [5, 5, 7, 1, 1],
            '5' => [7, 4, 7, 1, 7],
            '6' => [7, 4, 7, 5, 7],
            '7' => [7, 1, 2, 2, 2],
            '8' => [7, 5, 7, 5, 7],
            '9' => [7, 5, 7, 1, 7],
            'F' => [7, 4, 6, 4, 4],
            'P' => [7, 5, 7, 4, 4],
            'X' => [5, 5, 2, 5, 5],
            _ => continue,
        };
        for row in 0..10 {
            for col in 0..6 {
                let px = x + i as u32 * 8 + col;
                if glyph[row as usize / 2] & (4 >> (col / 2)) != 0 && px < image.width() {
                    image.put_pixel(px, y + row, color);
                }
            }
        }
    }
}
