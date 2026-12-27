mod support;

use serde_json::{Value, json};
use std::fs;
use support::Fork;

const CASE: &str = "characters/alpha/cases/jab.toml";
const MANIFEST: &str = "characters/alpha/character.toml";
const EFFECT: &str = "characters/alpha/effects/spark.toml";

#[test]
fn workshop_help_and_both_json_flag_positions_work() {
    let fork = Fork::new();
    let help = fork.command().arg("--help").output().unwrap();
    assert!(help.status.success());
    let text = String::from_utf8(help.stdout).unwrap();
    for name in [
        "demo", "test", "strip", "isolate", "pose", "build", "capture", "--json",
    ] {
        assert!(text.contains(name), "{text}");
    }
    let after = fork.command().args(["list", "--json"]).output().unwrap();
    assert!(after.status.success());
    let got: Value = serde_json::from_slice(&after.stdout).unwrap();
    assert_eq!(got, fork.run(0, &["list"]));
}

#[test]
fn clips_reject_gaps_and_verify_the_decoded_pixels_when_ffmpeg_is_available() {
    let fork = Fork::new();
    let frames = fork.path("frames");
    fs::create_dir(&frames).unwrap();
    for n in [1, 3] {
        image::RgbaImage::from_pixel(24, 16, image::Rgba([17, n, 190, 127]))
            .save(frames.join(format!("{n}.png")))
            .unwrap();
    }
    let bad = fork.run(2, &["clip", "frames"]);
    assert!(bad["reason"].as_str().unwrap().contains("consecutive"));
    if which::which("ffmpeg").is_ok() {
        use sha2::{Digest, Sha256};
        let pixels = [18, 0, 30, 0];
        image::RgbaImage::from_pixel(24, 16, image::Rgba(pixels))
            .save(frames.join("2.png"))
            .unwrap();
        let clip = fork.run(0, &["clip", "frames"]);
        let mut original = Sha256::new();
        for color in [[17, 1, 190, 127], pixels, [17, 3, 190, 127]] {
            original.update(color.repeat(24 * 16));
        }
        assert_eq!(clip["frames"], 3);
        assert_eq!(clip["rgba_sha256"], format!("{:x}", original.finalize()));
        assert!(fork.path(clip["path"].as_str().unwrap()).is_file());
    }
}

fn roster() -> Fork {
    let fork = Fork::new();
    fork.write(
        "characters/nova/character.toml",
        "id='nova'\narticles=[]\ndepends=['alpha']",
    );
    fork.write(
        "characters/nova/cases/duel.toml",
        "frames=1\n[[at]]\nframe=1\n\"p2.shield\"=9",
    );
    fork.write(
        "characters/nova/traces/duel.json",
        r#"[{"frame":1,"p2.shield":9}]"#,
    );
    fork
}

#[test]
fn roster_and_parallel_replay_are_stable() {
    let fork = roster();
    assert_eq!(
        fork.run(0, &["list"]),
        json!({"characters":{"alpha":["jab"],"nova":["duel"]}})
    );
    let a = fork.run(0, &["test"]);
    let b = fork.run(0, &["test", "--jobs", "2"]);
    assert_eq!(a["results"], b["results"]);
    assert_ne!(a["report"], b["report"]);
    let saved = fork.json(a["report"].as_str().unwrap());
    assert_eq!(saved["results"], b["results"]);
    assert_eq!(saved["results"][0]["mode"], "recorded");
    assert_eq!(saved["results"][0]["case"].as_str().unwrap().len(), 64);
    assert_eq!(
        fork.run(0, &["test", "nova", "alpha", "--jobs", "2"])["results"][0]["character"],
        "nova"
    );
}

#[test]
fn failed_case_reports_first_change_to_the_author() {
    let fork = roster();
    let old = fs::read_to_string(fork.path(CASE)).unwrap();
    fork.write(CASE, old.replacen("frame = 8", "frame = 7", 1));
    let data = fork.run(1, &["test", "--jobs", "2"]);
    let first = &data["results"][0];
    assert_eq!(
        first["failures"][0],
        json!({"frame":7,"field":"hit","expected":true,"observed":false})
    );
    assert_eq!(first["context"][0]["frame"], 6);
    assert_eq!(data["results"][1]["status"], "pass");
    let human = fork
        .command()
        .args(["test", "alpha", "--move", "jab"])
        .output()
        .unwrap();
    assert_eq!(human.status.code(), Some(1));
    assert!(
        String::from_utf8(human.stdout)
            .unwrap()
            .contains("frame 7 · hit expected true, observed false")
    );
}

#[test]
fn trace_override_is_scoped_and_an_error_does_not_hide_other_moves() {
    let fork = roster();
    fork.write("short.json", r#"[{"frame":1,"state":"jab","hit":false}]"#);
    let data = fork.run(
        2,
        &["test", "alpha", "--move", "jab", "--trace", "short.json"],
    );
    assert_eq!(data["results"][0]["status"], "blocked");
    assert_eq!(data["results"][0]["missing"].as_array().unwrap().len(), 15);
    assert_eq!(
        fork.run(2, &["test", "--trace", "short.json"])["status"],
        "error"
    );
    fork.write("characters/alpha/cases/broken.toml", "frames=2");
    let data = fork.run(2, &["test", "alpha"]);
    assert_eq!(data["results"][0]["status"], "error");
    assert_eq!(data["results"][1]["status"], "pass");
    assert_eq!(
        fork.run(0, &["test", "alpha", "--move", "jab"])["status"],
        "pass"
    );
}

#[test]
fn affected_roster_tracks_direct_shared_and_transitive_inputs() {
    let fork = roster();
    fork.run(0, &["new", "spring"]);
    for (path, expected) in [
        ("shared/jab.toml", json!(["alpha", "nova"])),
        ("characters/spring/cases/jab.toml", json!(["spring"])),
        ("characters/alpha", json!(["alpha", "nova"])),
        ("unrecognized", json!(["alpha", "nova", "spring"])),
    ] {
        assert_eq!(fork.run(0, &["plan", path])["affected"], expected);
    }
    fork.write(
        "characters/spring/character.toml",
        "id='spring'\ndepends=['nova']",
    );
    assert_eq!(
        fork.run(0, &["plan", "shared"])["affected"],
        json!(["alpha", "nova", "spring"])
    );
}

#[test]
fn ids_scaffolds_and_duplicates() {
    let fork = Fork::new();
    for name in ["..", "/tmp", "a/b", "-opt", "X", "9fish", "é"] {
        assert_eq!(fork.run(2, &["new", "--", name])["status"], "error");
    }
    fork.run(0, &["new", "spring"]);
    for dir in [
        "cases",
        "effects",
        "traces",
        "assets",
        "lua",
        "references",
        "captures",
        "layers",
        "readbacks",
    ] {
        assert!(fork.path("characters/spring").join(dir).is_dir());
    }
    assert_eq!(
        fork.run(1, &["test", "spring"])["results"][0]["status"],
        "untested"
    );
    fork.run(2, &["new", "spring"]);
    fork.run(2, &["test", "alpha", "alpha"]);
    fork.write(MANIFEST, "id='alpha'\nmod=123");
    fork.write("characters/spring/character.toml", "id='spring'\nmod='123'");
    assert!(
        fork.run(2, &["list"])["reason"]
            .as_str()
            .unwrap()
            .contains("duplicate")
    );
}

#[test]
fn failed_validation_and_missing_inputs_do_not_get_a_pass() {
    let fork = Fork::new();
    for bad in [
        "id='other'",
        "id='alpha'\nmod='abc'",
        "id='alpha'\nshared=['../Cargo.toml']",
        "id='alpha'\nshared=['missing.blend']",
        "id='alpha'\nrig='jab.toml'",
        "id='alpha'\ndepends=['missing']",
    ] {
        fork.write(MANIFEST, bad);
        assert_eq!(fork.run(2, &["list"])["status"], "error");
    }
}

#[test]
fn decisions_expire_when_any_evidence_changes() {
    let fork = Fork::new();
    let report = "out/example/report.json";
    fork.write(report, r#"{"status":"pass"}"#);
    fork.write("out/example/images/01.png", "before");
    let status = || fork.run(0, &["review", report, "status"]);
    assert_eq!(status()["status"], "awaiting review");
    fork.run(0, &["review", report, "approve", "--note", "seen"]);
    assert_eq!(status()["status"], "approve");
    assert_eq!(status()["note"], "seen");
    fork.write("out/example/images/01.png", "after");
    assert_eq!(
        fork.run(2, &["review", report, "status"])["status"],
        "stale"
    );
    assert_eq!(
        fork.run(1, &["review", report, "reject"])["status"],
        "reject"
    );
    fork.write(report, r#"{"status":"fail"}"#);
    assert_eq!(
        fork.run(2, &["review", report, "status"])["status"],
        "stale"
    );
}

#[cfg(unix)]
#[test]
fn a_character_cannot_redirect_a_trace_or_a_run_into_another_directory() {
    use std::os::unix::fs::symlink;

    let fork = Fork::new();
    let trace = fork.path("characters/alpha/traces/jab.json");
    let other = fork.path(".local/unrelated.json");
    fs::rename(&trace, &other).unwrap();
    symlink(&other, &trace).unwrap();
    let batch = fork.run(2, &["test", "alpha"]);
    assert_eq!(batch["results"][0]["status"], "error");
    symlink(fork.path(".local"), fork.path("out/alpha")).unwrap();
    assert_eq!(fork.run(2, &["isolate", EFFECT])["status"], "error");
    assert!(!fork.path(".local/spark").exists());
}

#[test]
fn assets_check_routes_rates_capsules_missing_clips_and_assets() {
    let fork = Fork::new();
    let spec = "id='alpha'\n[attacks.ATT_jab]\nroute=['hit']\nframes=8\nlast_frame={grounded_animation=15}";
    fork.write(MANIFEST, spec);
    let mut data = json!({"ATT_jab":{"windows":[{"key":"hit","length":8,"cancels":[]},
            {"key":"cancel","length":18,"cancels":["STRONG_RELEASED"]}],
            "clips":{"grounded_animation":{"frames":15,"seconds":0.25}}},
        "HB_arm":{"bodies":[{"bone":"arm","shapes":["SphylElems"]}]}});
    let validate = |d: &Value, code| {
        fork.write("assets.json", d.to_string());
        fork.run(code, &["validate", "alpha", "--saved", "assets.json"])
    };
    assert_eq!(validate(&data, 0)["status"], "pass");
    fork.write(MANIFEST, spec.replace("route=['hit']\n", ""));
    assert_eq!(validate(&data, 0)["assets"], 2);
    data["HB_arm"]["bodies"][0]["shapes"] = json!(["BoxElems"]);
    data["ATT_jab"]["clips"]["grounded_animation"]["seconds"] = json!(1);
    fork.write(MANIFEST, spec.replace("frames=8", "frames=6"));
    assert_eq!(validate(&data, 1)["issues"].as_array().unwrap().len(), 3);
    data["ATT_jab"]["clips"] = json!({});
    assert_eq!(validate(&data, 1)["issues"].as_array().unwrap().len(), 3);
    assert_eq!(validate(&json!({}), 2)["status"], "untested");
    assert_eq!(
        validate(&json!({"ATT_other":{"error":"no asset"}}), 1)["issues"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn project_budgets_distinguish_missing_declarations_and_warnings() {
    let fork = roster();
    fork.write("limits.toml", "article_limit=2\nclip_warning=3");
    fork.write(MANIFEST, "id='alpha'");
    assert_eq!(fork.run(1, &["budget"])["status"], "incomplete");
    fork.write(MANIFEST, "id='alpha'\narticles=['Pip']");
    fork.write(
        "characters/nova/character.toml",
        "id='nova'\narticles=['pip']",
    );
    assert_eq!(fork.run(1, &["budget"])["status"], "fail");
    fork.write(MANIFEST, "id='alpha'\narticles=['one','two']");
    assert_eq!(fork.run(1, &["budget"])["article_names"], 3);
    fork.write(MANIFEST, "id='alpha'\narticles=[]\nclips=4");
    assert_eq!(
        fork.run(0, &["budget"])["warnings"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn timing_scopes_accept_only_finite_nonnegative_milliseconds() {
    let fork = Fork::new();
    fork.write("time.json", r#"{"case":[10,5,9],"even":[1,3,4,5]}"#);
    let result = fork.run(0, &["cost", "time.json"]);
    assert_eq!(result["case"]["median_ms"], 9.);
    assert_eq!(result["even"]["median_ms"], 3.5);
    for bad in ["[]", "[10,5]", "[true,5,9]", "[-1,2,3]"] {
        fork.write("time.json", format!("{{\"case\":{bad}}}"));
        assert_eq!(fork.run(2, &["cost", "time.json"])["status"], "error");
    }
}

#[test]
fn live_work_never_uses_staged_replays() {
    let fork = Fork::new();
    assert_eq!(fork.run(2, &["capture", CASE])["status"], "blocked");
    assert_eq!(fork.run(2, &["sweep"])["results"][0]["status"], "blocked");
    fork.write(EFFECT, "frames=[1,2,3]\nsystem='/Game/Test'");
    assert!(
        fork.run(2, &["isolate", EFFECT])["reason"]
            .as_str()
            .unwrap()
            .contains("gpu = true")
    );
    fork.write(EFFECT, "frames=[601]\nsystem='/Game/Test'\ngpu=true");
    assert_eq!(fork.run(2, &["isolate", EFFECT])["status"], "error");
}

#[test]
fn git_diff_detects_weakened_assertions_and_new_untracked_evidence() {
    let fork = Fork::new();
    fork.git(&["init", "-b", "main"]);
    fork.git(&["add", "characters", "shared"]);
    fork.git(&["commit", "-m", "baseline"]);
    fork.write(
        CASE,
        "pending='reworking'\nframes=16\n[[expect]]\nframe=1\nhit=false\ntol=2",
    );
    fork.write("characters/alpha/references/jab/1.png", "new");
    fork.write("characters/alpha/layers/jab/1.png", "new");
    fork.write("characters/alpha/readbacks/attacks.json", "{}");
    fs::remove_file(fork.path(EFFECT)).unwrap();
    let diff = fork.run(0, &["case-changes", "HEAD"]);
    let rows = diff["changes"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0]["change"], "case edited");
    let reasons = rows[0]["review"].as_array().unwrap();
    for reason in [
        "wider tolerance at 1",
        "removed state at 1",
        "fewer expect rows",
        "marked pending",
    ] {
        assert!(reasons.contains(&json!(reason)), "{rows:?}");
    }
    assert_eq!(rows[1]["change"], "removed");
    assert!(rows[2..].iter().all(|row| row["change"] == "evidence"));
    fork.write(CASE, "frames=16\n[[expect]]\nframe=1\nstate=['jab','idle']");
    let relaxed = fork.run(0, &["case-changes", "HEAD"]);
    let reasons = relaxed["changes"][0]["review"].as_array().unwrap();
    assert!(reasons.contains(&json!("added state alternative at 1")));
    assert_eq!(
        fork.run(2, &["case-changes", "--", "--help"])["status"],
        "error"
    );
}

#[cfg(unix)]
#[test]
fn saved_strips_refuse_redirected_frame_folders_and_layers() {
    use std::os::unix::fs::symlink;
    let fork = Fork::new();
    fork.copy("characters/clairen", "characters/clairen");
    fork.copy("characters/armando", "characters/armando");
    let base = fork.path("characters/clairen");
    let reference = base.join("references/ftilt");
    let moved = fork.path(".local/frames");
    fs::rename(&reference, &moved).unwrap();
    symlink(&moved, &reference).unwrap();
    let strip = || fork.run(2, &["strip", "clairen", "ftilt"]);
    assert_eq!(strip()["status"], "error");
    fs::remove_file(&reference).unwrap();
    fs::rename(&moved, &reference).unwrap();
    let layer = base.join("layers/ftilt/009.png");
    fs::rename(&layer, fork.path(".local/other.png")).unwrap();
    symlink(fork.path(".local/other.png"), layer).unwrap();
    let message = strip();
    assert_eq!(message["status"], "error");
    assert!(!message.to_string().contains(".local"));
}

#[test]
fn saved_pose_and_layer_can_be_inspected_offline() {
    let fork = Fork::empty();
    fork.copy("characters/clairen", "characters/clairen");
    fork.copy("characters/armando", "characters/armando");
    let strip = fork.run(0, &["strip", "clairen", "ftilt"]);
    assert_eq!(strip["frames"], 16);
    assert!(strip["first_change"].is_null());
    assert_eq!(strip["verdict"]["status"], "pass");
    assert!(Path::new(strip["inspector"].as_str().unwrap()).is_file());
    fork.write("onset.toml", "frames=[8,9,10]\nmode='onset'");
    let fx = fork.run(
        0,
        &["particles", "onset.toml", "characters/clairen/layers/ftilt"],
    );
    assert_eq!(fx["first"], 8);
    assert_eq!(fx["status"], "pass");
}

#[test]
fn shipped_projects_replay_without_their_host_applications() {
    let fork = Fork::empty();
    let projects = ["armando", "clairen", "hodan"];
    for name in projects {
        let folder = format!("characters/{name}");
        fork.copy(&folder, &folder);
    }
    let report = fork.run(0, &["test", "--jobs", "2"]);
    assert_eq!(report["results"].as_array().unwrap().len(), 11);
    let mut played = 0;
    let mut ticks = 0;
    let mut stills = 0;
    for row in report["results"].as_array().unwrap() {
        let id = row["character"].as_str().unwrap();
        let action = row["move"].as_str().unwrap();
        let trace = format!("characters/{id}/traces/{action}");
        let meta = format!("{trace}.meta.json");
        if !fork.path(&meta).exists() {
            continue;
        }
        let receipt = fork.json(&meta);
        assert_eq!(receipt["adapter"], "workshop-cpu");
        assert_eq!(receipt["players"][0], id);
        assert_eq!(receipt["build"].as_str().unwrap().len(), 64);
        let frames = fork.json(&format!("{trace}.json"));
        ticks += frames.as_array().unwrap().len();
        for (i, sample) in frames.as_array().unwrap().iter().enumerate() {
            assert_eq!(
                sample["sim_tick"],
                receipt["origin"].as_u64().unwrap() + i as u64
            );
            assert_eq!(sample["frame"], i + 1);
        }
        for file in fs::read_dir(fork.path(format!("characters/{id}/references/{action}"))).unwrap()
        {
            let shot = file.unwrap().path();
            let frame: usize = shot.file_stem().unwrap().to_str().unwrap().parse().unwrap();
            assert_eq!(frames[frame - 1]["frame"], frame);
            assert!(image::image_dimensions(shot).is_ok());
            stills += 1;
        }
        played += 1;
    }
    assert_eq!((played, ticks, stills), (7, 212, 22));
    assert_eq!(fork.run(0, &["budget"])["article_names"], 12);
    for name in projects {
        let saved = format!("characters/{name}/readbacks/attacks.json");
        assert_eq!(
            fork.run(0, &["validate", name, "--saved", &saved])["status"],
            "pass"
        );
    }
}

#[test]
fn recorded_kit_stills_match_the_opponents_server_ticks() {
    let fork = Fork::new();
    fork.copy("characters/clairen", "characters/clairen");
    fork.copy("characters/armando", "characters/armando");
    let run = fork.run(
        0,
        &["strip", "clairen", "tipper_hit", "--frames", "37,38,39"],
    );
    assert_eq!(run["single"], true);
    assert_eq!(run["verdict"]["status"], "pass");
    let path =
        std::path::Path::new(run["inspector"].as_str().unwrap()).with_file_name("report.json");
    let report = fork.json(path.to_str().unwrap());
    assert_eq!(report["frames"][0]["sample"]["p2.state"], "IDLE");
    let contact = &report["frames"][1];
    assert_eq!(contact["frame"], 38);
    assert_eq!(contact["sample"]["sim_tick"], 278);
    assert_eq!(contact["sample"]["p2.state"], "HITSTUN_MEDIUM");
    assert_eq!(contact["sample"]["p2.damage"], 9);
    assert_eq!(report["frames"][2]["sample"]["p2.hitpause"], 30);
    assert_eq!(
        fork.run(2, &["capture", "characters/clairen/cases/tipper_hit.toml"])["status"],
        "blocked"
    );
}

#[test]
fn selected_strip_is_annotated_without_altering_the_readback() {
    let fork = Fork::new();
    fork.copy("characters/clairen", "characters/clairen");
    fork.copy("characters/armando", "characters/armando");
    let before = fork.path("characters/clairen/references/ftilt/009.png");
    let original = fs::read(&before).unwrap();
    for frames in ["7,7", "9,8", "1,2,3,4,5,6,7", "17"] {
        assert_eq!(
            fork.run(2, &["strip", "clairen", "ftilt", "--frames", frames])["status"],
            "error"
        );
    }
    let result = fork.run(
        0,
        &[
            "strip", "clairen", "ftilt", "--frames", "7,8,9,12", "--boxes",
        ],
    );
    assert_eq!(result["frames"], 16);
    assert_eq!(result["verdict"]["status"], "pass");
    let page = image::open(result["strip"].as_str().unwrap())
        .unwrap()
        .into_rgba8();
    assert_eq!(page.dimensions(), (2148, 484));
    assert_eq!(page[(0, 0)].0, [255; 4]);
    assert_eq!(page[(600, 75)].0, [0, 115, 53, 255]);
    let cyan = [0, 187, 255, 255];
    assert!(page.pixels().any(|p| p.0 == cyan));
    let reference = image::open(fork.path("characters/clairen/references/ftilt/007.png"))
        .unwrap()
        .into_rgba8();
    assert!(image::imageops::crop_imm(&page, 20, 144, 512, 320).to_image() == reference);
    assert_eq!(fs::read(before).unwrap(), original);
}

use std::path::Path;

#[test]
fn inputs_export_and_compare_from_non_project_directories() {
    let fork = Fork::new();
    let result = fork.run(0, &["inputs", CASE, "p1", "--start", "90"]);
    let script = fork.json(result["script"].as_str().unwrap());
    assert_eq!(script["players"][0]["inputs"][0]["startFrame"], 90);
    fs::remove_dir_all(fork.path("characters")).unwrap();
    for dir in ["a", "b"] {
        fs::create_dir(fork.path(dir)).unwrap();
        image::RgbaImage::new(8, 8)
            .save(fork.path(dir).join("001.png"))
            .unwrap();
    }
    let report = fork.run(0, &["compare", "a", "b"]);
    assert_eq!(report["frames"], 1);
    assert!(report["first_change"].is_null());
    image::RgbaImage::new(8, 8)
        .save(fork.path("b/003.png"))
        .unwrap();
    assert!(
        fork.run(2, &["clip", "b"])["reason"]
            .as_str()
            .unwrap()
            .contains("consecutive")
    );
}

#[test]
fn kit_checks_ignore_old_verdict_flags() {
    let fork = Fork::new();
    fork.write(
        "saved/rig.json",
        json!({"positions":[{"fist":[0,0,0]},{"fist":[20,0,0]}],
        "frames":2,"bones":["fist"]})
        .to_string(),
    );
    let mut kit = json!({"status":"pass","samples":[{"fist":[0,0,0]},{"fist":[0,0,0]}],
        "intervals":1,"bones":["fist"],"seconds":1./60.});
    fork.write("saved/kit.json", kit.to_string());
    let result = fork.run(1, &["kit-check", "saved"]);
    assert_eq!(result["worst_cm"], json!([20., "fist", 2]));
    assert_eq!(result["errors"], json!(["joint displacement changed"]));
    kit["samples"] = json!([{}]);
    kit["bones"] = json!([]);
    fork.write("saved/kit.json", kit.to_string());
    let result = fork.run(1, &["kit-check", "saved"]);
    assert_eq!(
        result["errors"],
        json!(["missing bones", "clip duration or sample rate changed"])
    );
}
