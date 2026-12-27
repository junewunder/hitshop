//! Use one bundled typeface so exports also work on hosts without fonts.
use ab_glyph::{Font, FontRef, ScaleFont, point};
use image::{Rgba, RgbaImage};
use std::sync::LazyLock;

pub const PAPER: Rgba<u8> = Rgba([255, 255, 255, 255]);
pub const INK: Rgba<u8> = Rgba([0, 0, 0, 255]);
pub const ACTIVE: Rgba<u8> = Rgba([0, 115, 53, 255]);

static FONT: LazyLock<FontRef<'static>> = LazyLock::new(|| {
    FontRef::try_from_slice(include_bytes!("font/Roboto-Medium.ttf"))
        .expect("bundled Roboto Medium")
});

/// Typeset one line, shortening it by measured width if necessary.
pub fn label(
    page: &mut RgbaImage,
    [x, baseline, width]: [u32; 3],
    text: &str,
    size: f32,
    ink: Rgba<u8>,
    right: bool,
) {
    let font = FONT.as_scaled(size);
    let end = font.scaled_glyph('…');
    let mut glyphs = Vec::new();
    let mut pen = 0.;
    for ch in text.trim().chars().filter(|ch| !ch.is_control()) {
        let mut glyph = font.scaled_glyph(ch);
        let advance = font.h_advance(glyph.id);
        if pen + advance > width as f32 {
            let extra = font.h_advance(end.id);
            while pen + extra > width as f32 {
                let Some((_, prior)) = glyphs.pop() else {
                    return;
                };
                pen = prior;
            }
            glyph = end;
            glyphs.push((glyph, pen));
            pen += extra;
            break;
        }
        glyphs.push((glyph, pen));
        pen += advance;
    }
    let left = x as f32 + if right { width as f32 - pen } else { 0. };
    for (mut glyph, offset) in glyphs {
        glyph.position = point(left + offset, baseline as f32);
        let Some(shape) = font.outline_glyph(glyph) else {
            continue;
        };
        let min = shape.px_bounds().min;
        shape.draw(|px, py, coverage| {
            let (x, y) = (min.x as i32 + px as i32, min.y as i32 + py as i32);
            if let Some(p) = page.get_pixel_mut_checked(x as u32, y as u32) {
                for (channel, value) in p.0.iter_mut().zip(ink.0) {
                    *channel = (f32::from(*channel) * (1. - coverage) + f32::from(value) * coverage)
                        .round() as u8;
                }
            }
        });
    }
}
