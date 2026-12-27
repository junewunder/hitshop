use super::*;
use crate::{cases::Case, demo, runtime::finish_effect};
use tempfile::TempDir;

struct Scene {
    _dir: TempDir,
    a: PathBuf,
    b: PathBuf,
    out: PathBuf,
}

const BLACK: Rgba<u8> = Rgba([0, 0, 0, 255]);
const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);
fn save(root: &Path, name: &str, color: Rgba<u8>) {
    RgbaImage::from_pixel(12, 12, color)
        .save(root.join(name))
        .unwrap();
}

impl Scene {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let [a, b, out] = ["a", "b", "out"].map(|s| dir.path().join(s));
        for path in [&a, &b, &out] {
            fs::create_dir(path).unwrap();
        }
        for path in [&a, &b] {
            save(path, "1.png", BLACK);
        }
        Self {
            _dir: dir,
            a,
            b,
            out,
        }
    }

    fn compare(&self) -> Result<Value> {
        Comparison::default().render(&self.a, &self.b, &self.out)
    }

    fn visibility(&self, rule: Value) -> Value {
        visibility(&self.a, &serde_json::from_value(rule).unwrap()).unwrap()
    }
}

#[test]
fn alpha_and_hidden_color_are_part_of_the_difference() {
    let s = Scene::new();
    let mut im = RgbaImage::from_pixel(12, 12, BLACK);
    im.put_pixel(3, 4, Rgba([0, 0, 0, 254]));
    im.save(s.b.join("1.png")).unwrap();
    let r = s.compare().unwrap();
    assert_eq!(r["frames"][0]["changed"], 1);
    assert_eq!(r["frames"][0]["bounds"], json!([3, 4, 4, 5]));
    save(&s.a, "1.png", Rgba([0; 4]));
    save(&s.b, "1.png", Rgba([20, 30, 40, 0]));
    assert_eq!(s.compare().unwrap()["frames"][0]["changed"], 144);
    assert_eq!(s.visibility(json!({"frames":[1]}))["peak"], 0);
}

#[test]
fn missing_pair_and_bad_filename() {
    let s = Scene::new();
    save(&s.a, "2.png", BLACK);
    assert!(s.compare().unwrap_err().to_string().contains("unpaired"));
    save(&s.a, "stray.png", BLACK);
    assert!(
        s.compare()
            .unwrap_err()
            .to_string()
            .contains("frame number")
    );
}

#[test]
fn different_canvas_and_changing_canvas() {
    let s = Scene::new();
    RgbaImage::new(12, 11).save(s.a.join("1.png")).unwrap();
    assert!(s.compare().unwrap_err().to_string().contains("dimensions"));
    RgbaImage::new(12, 11).save(s.b.join("1.png")).unwrap();
    for dir in [&s.a, &s.b] {
        save(dir, "2.png", BLACK);
    }
    assert!(
        s.compare()
            .unwrap_err()
            .to_string()
            .contains("canvas size changed")
    );
}

#[test]
fn duplicate_frame_and_duplicate_trace() {
    let s = Scene::new();
    save(&s.a, "before-01.png", BLACK);
    assert!(s.compare().unwrap_err().to_string().contains("duplicate"));
    let trace = [json!({"frame":1}), json!({"frame":1})];
    assert!(
        Comparison {
            trace: &trace,
            ..Default::default()
        }
        .render(&s.b, &s.b, &s.out)
        .unwrap_err()
        .to_string()
        .contains("duplicate sample")
    );
}

#[test]
fn missing_reference_layer_and_wrong_layer_canvas() {
    let s = Scene::new();
    let fx = s.out.join("fx");
    fs::create_dir(&fx).unwrap();
    save(&fx, "2.png", BLACK);
    let comparison = Comparison {
        layer: Some(&fx),
        ..Default::default()
    };
    assert!(
        comparison
            .render(&s.a, &s.b, &s.out)
            .unwrap_err()
            .to_string()
            .contains("isolated")
    );
    fs::remove_file(fx.join("2.png")).unwrap();
    RgbaImage::new(2, 2).save(fx.join("1.png")).unwrap();
    assert!(
        comparison
            .render(&s.a, &s.b, &s.out)
            .unwrap_err()
            .to_string()
            .contains("canvas")
    );
}

#[test]
fn report_escapes_html_and_aligns_by_number() {
    let s = Scene::new();
    save(&s.a, "before-008.png", BLACK);
    save(&s.b, "jab8.png", RED);
    let trace = [json!({"frame":8,"state":"</script><b>bad"})];
    let result = Comparison {
        trace: &trace,
        ..Default::default()
    }
    .render(&s.a, &s.b, &s.out)
    .unwrap();
    let page = fs::read_to_string(s.out.join("index.html")).unwrap();
    assert!(!page.contains("</script><b>"));
    assert!(page.contains("\\u003c/script>"));
    assert_eq!(result["first_change"], 8);
    assert_eq!(result["gaps"], json!([[1, 8]]));
    assert_eq!(result["alignment"], "partial trace");
    assert!(result["frames"][0]["sample"].is_null());
    assert_eq!(result["frames"][1]["sample"], trace[0]);
    assert!(result.get("assets").is_none());
}

#[test]
fn sheets_paginate_in_numeric_order() {
    let s = Scene::new();
    for frame in (2..=25).rev() {
        for root in [&s.a, &s.b] {
            save(root, &format!("{frame}.png"), BLACK);
        }
    }
    let r = s.compare().unwrap();
    assert_eq!(r["frames"][9]["frame"], 10);
    assert!(r["first_change"].is_null());
    assert_eq!(
        image::image_dimensions(s.out.join("strip-001.png")).unwrap(),
        (960, 1020)
    );
    assert_eq!(
        image::image_dimensions(s.out.join("strip-002.png")).unwrap(),
        (960, 170)
    );
}

#[test]
fn delayed_swipe_fails_the_onset_check() {
    let s = Scene::new();
    demo::demo(&s.out).unwrap();
    let rule = serde_json::from_value(json!({"frames":[8,9],"mode":"onset"})).unwrap();
    let fx = visibility(&s.out.join("isolated"), &rule).unwrap();
    assert_eq!(fx["first"], 9);
    assert_eq!(fx["status"], "fail");
}

#[test]
fn standalone_delays_the_pose_boxes_and_swipe_together() {
    let s = Scene::new();
    let report = demo::demo(&s.out).unwrap();
    assert_eq!(report["first_change"], 2);
    let first = &report["verdict"]["failures"][0];
    assert_eq!(first["frame"], 8);
    assert_eq!(first["field"], "window");
    assert_eq!(first["expected"], "Active");
    assert_eq!(first["observed"], "Startup");
    let rows = &report["frames"];
    assert_eq!(rows[7]["sample"]["hit"], false);
    assert_eq!(rows[7]["sample"]["visible"], false);
    assert_eq!(rows[8]["sample"]["visible"], true);
    assert_eq!(
        rows[8]["sample"]["hitboxes"][2]["special_effect"],
        "TIPPER_STUN"
    );
    assert_eq!(rows[8]["sample"]["hitboxes"][2]["radius"], 45.71);
    assert!(rows[8]["sample"]["hitboxes"][2]["from"].is_null());
    assert_eq!(rows[9]["sample"]["reach_cm"], 307.92);
    assert_eq!(
        rows[9]["sample"]["hitboxes"][2]["from"]["x"],
        rows[8]["sample"]["hitboxes"][2]["x"]
    );
    assert_eq!(rows[9]["candidate"], rows[8]["reference"]);
    assert_eq!(report["layer"], true);
    let debug_page = fs::read(s.out.join("index.html")).unwrap();
    assert!(
        debug_page == include_bytes!("../../Hitshop.html").as_slice(),
        "rerun hitshop standalone after changing the demo or viewer"
    );
}

#[test]
fn spawned_does_not_mean_visible() {
    let c = Case::parse(json!({"frames":1,"at":[{"frame":1,"effect":true}]})).unwrap();
    assert_eq!(
        c.judge(&[json!({"frame":1,"effect":true})]).unwrap()["status"],
        "pass"
    );
    let s = Scene::new();
    assert_eq!(s.visibility(json!({"frames":[1]}))["status"], "fail");
}

#[test]
fn blink_and_incomplete_sequences() {
    let s = Scene::new();
    save(&s.a, "2.png", RED);
    assert_eq!(s.visibility(json!({"frames":[2,3]}))["status"], "pass");
    assert_eq!(
        s.visibility(json!({"frames":[2,3],"mode":"all"}))["status"],
        "blocked"
    );
    assert_eq!(
        s.visibility(json!({"frames":[2],"mode":"onset"}))["status"],
        "pass"
    );
    assert_eq!(s.visibility(json!({"frames":[1]}))["next_lit"], 2);
    assert_eq!(
        s.visibility(json!({"frames":[2,4],"mode":"onset"}))["missing"],
        json!([3, 4])
    );
    save(&s.a, "1.png", RED);
    assert_eq!(
        s.visibility(json!({"frames":[2],"mode":"onset"}))["status"],
        "fail"
    );
}

#[test]
fn reference_control_alpha_and_strict_floor() {
    let s = Scene::new();
    save(&s.a, "background.png", RED);
    save(&s.a, "1.png", RED);
    assert_eq!(s.visibility(json!({"frames":[1]}))["peak"], 0);
    save(&s.a, "1.png", Rgba([255, 0, 0, 243]));
    assert_eq!(s.visibility(json!({"frames":[1]}))["peak"], 0);
    save(&s.a, "1.png", Rgba([255, 0, 0, 242]));
    assert_eq!(s.visibility(json!({"frames":[1]}))["peak"], 144);
}

#[test]
fn invalid_particle_contracts() {
    for rule in [
        json!({"frames":[]}),
        json!({"frames":[0],"mode":"onset"}),
        json!({"frames":[2,1]}),
        json!({"frames":[1,1]}),
        json!({"frames":[1],"floor":255}),
        json!({"frames":[1],"min_pixels":0}),
    ] {
        assert!(
            serde_json::from_value::<Effect>(rule)
                .unwrap()
                .range()
                .is_err()
        );
    }
}

#[test]
fn a_mistyped_last_age_does_not_allocate_every_missing_frame() {
    let s = Scene::new();
    let result = s.visibility(json!({"frames":[1,u32::MAX],"mode":"onset"}));
    assert_eq!(result["status"], "blocked");
    assert_eq!(result["missing_count"], u32::MAX);
    assert_eq!(result["missing"].as_array().unwrap().len(), 36_000);
}

#[test]
fn active_but_dark_and_float_readback() {
    let s = Scene::new();
    write(&s.out.join("isolate.json"), &json!({"active":{"1":true}})).unwrap();
    fs::write(s.out.join("0001.rgb"), vec![0; 256 * 256 * 3]).unwrap();
    let rule = serde_json::from_value(json!({"frames":[1]})).unwrap();
    let result = finish_effect(s._dir.path(), &s.out, "rig", "spark", &rule).unwrap();
    assert_eq!(result["reason"], "active but dark");
    assert_eq!(result["status"], "fail");
    fs::write(
        s.out.join("0002.f32"),
        1.0f32.to_le_bytes().repeat(256 * 256 * 3),
    )
    .unwrap();
    let rule = serde_json::from_value(json!({"frames":[2],"mode":"onset"})).unwrap();
    let result = finish_effect(s._dir.path(), &s.out, "rig", "spark", &rule).unwrap();
    assert_eq!(result["status"], "pass");
    assert_eq!(result["first"], 2);
    assert_eq!(result["peak"], 65536);
}
