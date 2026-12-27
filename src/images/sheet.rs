use std::path::Path;

use anyhow::Result;
use image::{RgbaImage, imageops};

use super::label::{INK, PAPER, label};
pub struct Sheet {
    page: RgbaImage,
    used: u32,
}

impl Sheet {
    pub fn new() -> Self {
        Self {
            page: RgbaImage::from_pixel(960, 1020, PAPER),
            used: 0,
        }
    }

    pub fn add(&mut self, image: &RgbaImage, frame: u32, changed: Option<u64>) {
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
        let detail = changed
            .filter(|v| *v > 0)
            .map(|v| format!("   {v} px changed"))
            .unwrap_or_default();
        label(
            &mut self.page,
            [x + 6, y + 14, 228],
            &format!("F{frame}{detail}"),
            17.,
            INK,
            false,
        );
    }

    pub fn save(&mut self, out: &Path, index: usize) -> Result<()> {
        imageops::crop_imm(&self.page, 0, 0, 960, self.used.div_ceil(4) * 170)
            .to_image()
            .save(out.join(format!("strip-{index:03}.png")))?;
        if self.used == 24 {
            self.page.pixels_mut().for_each(|p| *p = PAPER);
        }
        self.used = 0;
        Ok(())
    }
}
