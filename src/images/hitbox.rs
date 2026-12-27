//! Rasterize once in evidence coordinates. The inspector gets a transparent
//! PNG and the selected strip composites that same layer onto a copy.
use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize, Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

#[derive(Deserialize)]
struct Volume {
    #[serde(flatten)]
    end: Point,
    from: Option<Point>,
    radius: f64,
    hit_response: Option<String>,
    special_effect: Option<String>,
    projectile_interaction: Option<String>,
}

impl Volume {
    // Display RGB sampled in Training Room. The tipper effect changes the
    // outline only. A box's name and its place in the array don't set its hue.
    fn colors(&self) -> ([u8; 3], [u8; 3]) {
        let fill = match self.hit_response.as_deref().unwrap_or("HIT") {
            "GRAB" => [255, 137, 255],
            "HIT_GRAB" => [255, 137, 195],
            "DETECT" | "DETECT_ALL" | "KILL_PROJECTILES" => [255, 202, 79],
            "HIT" if self.projectile_interaction.as_deref() == Some("CAN_ONLY_HIT_PROJECTILES") => {
                [255, 202, 79]
            }
            _ => [255, 93, 93],
        };
        let stroke = match self.special_effect.as_deref() {
            Some("TIPPER_STUN" | "AUTO_TIPPER_ONLY") => [0, 187, 255],
            _ => fill,
        };
        (fill, stroke)
    }

    fn paint(&self, image: &mut RgbaImage) -> Result<()> {
        let start = self.from.unwrap_or(self.end);
        let end = self.end;
        let (dx, dy) = (end.x - start.x, end.y - start.y);
        let length2 = dx * dx + dy * dy;
        let r = self.radius;
        ensure!(
            length2.is_finite() && r.is_finite() && r > 0.,
            "invalid hitbox"
        );
        let bounds = |a: f64, b: f64, limit: u32| {
            let lo = (a.min(b) - r - 1.).floor() as u32;
            let hi = (a.max(b) + r + 1.).ceil() as u32;
            lo..hi.min(limit)
        };
        let (fill, stroke) = self.colors();
        let width = (r * 0.09).max(1.);
        for y in bounds(start.y, end.y, image.height()) {
            for x in bounds(start.x, end.x, image.width()) {
                // Distance to the closest point on the sweep. A stationary
                // hitbox degenerates to a circle, including on its first tick.
                let px = f64::from(x) + 0.5 - start.x;
                let py = f64::from(y) + 0.5 - start.y;
                let t = if length2 > 0. {
                    ((px * dx + py * dy) / length2).clamp(0., 1.)
                } else {
                    0.
                };
                let d = (px - t * dx).hypot(py - t * dy);
                if d > r {
                    continue;
                }
                let [red, green, blue] = if d >= r - width {
                    stroke
                } else if (x % 5 + 2 * (y % 5)) % 5 >= 3 {
                    fill
                } else {
                    continue;
                };
                image.put_pixel(x, y, Rgba([red, green, blue, 255]));
            }
        }
        Ok(())
    }
}

pub(super) fn overlay(sample: &Value, size: (u32, u32)) -> Result<Option<RgbaImage>> {
    let Some(shapes) = sample["hitboxes"].as_array().filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let mut image = RgbaImage::new(size.0, size.1);
    // The first box in the window has priority where volumes overlap.
    for shape in shapes.iter().rev() {
        let volume =
            Volume::deserialize(shape).context("expected hitbox x, y and radius in pixels")?;
        volume.paint(&mut image)?;
    }
    Ok(Some(image))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn palette(response: &str, effect: &str, interaction: &str) -> ([u8; 3], [u8; 3]) {
        let volume: Volume = serde_json::from_value(json!({
            "x":4, "y":10, "radius":3,
            "name":"Tipper", "hit_response":response, "special_effect":effect,
            "projectile_interaction":interaction
        }))
        .unwrap();
        volume.colors()
    }

    #[test]
    fn response_selects_the_fill_and_tipper_changes_only_the_outline() {
        let red = [255, 93, 93];
        let orange = [255, 202, 79];
        for (response, rgb) in [
            ("HIT", red),
            ("GRAB", [255, 137, 255]),
            ("HIT_GRAB", [255, 137, 195]),
            ("DETECT", orange),
            ("DETECT_ALL", orange),
            ("KILL_PROJECTILES", orange),
        ] {
            // Even a box named Tipper is ordinary without the special effect.
            assert_eq!(palette(response, "NONE", "DEFAULT"), (rgb, rgb));
        }
        for effect in ["TIPPER_STUN", "AUTO_TIPPER_ONLY"] {
            assert_eq!(palette("HIT", effect, "DEFAULT"), (red, [0, 187, 255]));
        }
        assert_eq!(
            palette("HIT", "NONE", "CAN_ONLY_HIT_PROJECTILES"),
            (orange, orange)
        );
    }

    #[test]
    fn swept_tipper_has_a_stippled_interior_and_a_continuous_rim() {
        let row = json!({"hitboxes":[{"x":30,"y":10,"from":{"x":10,"y":10},
            "radius":6,"special_effect":"TIPPER_STUN"}]});
        let mask = overlay(&row, (40, 20)).unwrap().unwrap();
        for x in 10..30 {
            assert_eq!(mask[(x, 4)], Rgba([0, 187, 255, 255]));
            for y in 7..13 {
                let expected = if (x + 2 * y) % 5 >= 3 {
                    [255, 93, 93, 255]
                } else {
                    [0; 4]
                };
                assert_eq!(mask[(x, y)], Rgba(expected));
            }
        }
        assert_eq!(mask[(4, 10)], mask[(35, 10)]);
        assert_eq!(mask[(36, 10)][3], 0);
        assert_eq!(mask[(20, 3)][3], 0);
    }

    #[test]
    fn missing_empty_and_invalid_boxes_remain_distinct() {
        assert!(overlay(&Value::Null, (8, 8)).unwrap().is_none());
        assert!(overlay(&json!({"hitboxes":[]}), (8, 8)).unwrap().is_none());
        for shape in [
            json!({"x":2,"y":2}),
            json!({"x":1,"y":1,"radius":-1}),
            json!({"x":1,"y":1,"radius":1,"from":{"x":0}}),
        ] {
            assert!(overlay(&json!({"hitboxes":[shape]}), (8, 8)).is_err());
        }
        let point = json!({"hitboxes":[{"x":0,"y":0,"radius":3}]});
        let mask = overlay(&point, (5, 4)).unwrap().unwrap();
        assert_eq!(mask[(2, 0)], Rgba([255, 93, 93, 255]));
    }
}
