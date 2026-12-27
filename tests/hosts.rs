//! This test executable doubles as the configured external host process. No
//! editor installation, shell, alternate language or special app mode is needed.
mod support;

use std::env;
use std::fs;
use std::path::Path;

use libtest_mimic::{Arguments, Trial};
use serde_json::{Value, json};
use support::Fork;

const CASE: &str = "characters/alpha/cases/jab.toml";
const EFFECT: &str = "characters/alpha/effects/spark.toml";
const POINTER: &str = "out/alpha/build/latest.json";

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-b") => blender(&args),
        Some("runtime") => runtime(Path::new(&args[1])),
        Some("editor") => editor(Path::new(&args[1]), Path::new(&args[2])),
        _ => libtest_mimic::run(
            &Arguments::from_args(),
            vec![
                Trial::test("cache_reuse_and_atomic_publication", || {
                    cache();
                    Ok(())
                }),
                Trial::test("force_drill_and_kit_round_trip", || {
                    kit();
                    Ok(())
                }),
                Trial::test("custom_runner_provenance_and_live_images", || {
                    capture();
                    Ok(())
                }),
                Trial::test("manual_receipt_and_stale_detection", || {
                    manual();
                    Ok(())
                }),
                Trial::test("gui_and_invalid_receipts", || {
                    gui();
                    Ok(())
                }),
                Trial::test("workshop_input_playback", || {
                    playback();
                    Ok(())
                }),
                Trial::test("preview_saves_and_validates_the_editor_readback", || {
                    preview();
                    Ok(())
                }),
                Trial::test("default_build_omits_manual_and_non_rig_projects", || {
                    default_build();
                    Ok(())
                }),
                Trial::test("blender_measurement_failures", || {
                    bad_exports();
                    Ok(())
                }),
            ],
        )
        .exit(),
    }
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}
fn write(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn blender(args: &[String]) {
    assert!(args.iter().any(|arg| arg == "--disable-autoexec"));
    let request = read(Path::new(args.last().unwrap()));
    let folder = Path::new(request["out"].as_str().unwrap());
    assert_eq!(request["operation"], "export");
    assert!(Path::new(request["rig"]["source"].as_str().unwrap()).is_file());
    let action = request["rig"]["action"].as_str().unwrap();
    if action == "Fail" {
        std::process::exit(1);
    }
    if action == "Changing" {
        fs::write("characters/alpha/changed", "during export").unwrap();
    }
    let a = json!({"Base":[[0,0,0],[1,0,0,0]],"Hand":[[0,0,1],[1,0,0,0]]});
    let b = json!({"Base":[[0,0,0],[1,0,0,0]],"Hand":[[1,0,1],[1,0,0,0]]});
    let mut source = json!({"blender":"fixture","fps":60,"scale":1,"roots":["Base"],"weights":{"Body":0},"poses":[a,b]});
    let mut actual = json!({"skins":["Body"],"poses":[a,b]});
    match action {
        "Rotate" => actual["poses"][1]["Base"][1] = json!([0., 1., 0., 0.]),
        "Move" => actual["poses"][1]["Hand"][0] = json!([0., 0., 1.]),
        "Unweighted" => source["weights"]["Body"] = json!(2),
        "Root" => source["roots"] = json!(["Base", "Hand"]),
        "Rate" => source["fps"] = json!(24),
        "Short" => actual["poses"] = json!([a]),
        "NoSkin" => actual["skins"] = json!([]),
        "Missing" => {
            actual["poses"][1].as_object_mut().unwrap().remove("Hand");
        }
        _ => {}
    }
    for file in ["clip.fbx", "mesh.fbx"] {
        fs::write(folder.join(file), action).unwrap();
    }
    write(&folder.join("source.json"), &source);
    write(&folder.join("reimport.json"), &actual);
    write(
        &folder.join("preview.jsonl"),
        &json!([[0, [[0, 0, 0], [0, 0, 1], [1, 0, 1]]]]),
    );
}

fn runtime(dir: &Path) {
    assert!(dir.is_absolute());
    let request = read(&dir.join("request.json"));
    assert_eq!(request["case"]["frames"], 16);
    assert_eq!(request["case"]["input"][0]["buttons"][0], "attack");
    assert_eq!(request["inputs"][CASE].as_str().unwrap().len(), 64);
    assert!(Path::new(".local/runtime/.hitshop-lock").is_dir());
    fs::copy("characters/alpha/traces/jab.json", dir.join("trace.json")).unwrap();
    write(
        &dir.join("capture.json"),
        &json!({"adapter":"rust-test","build":"example-1"}),
    );
    for subdir in ["images", "isolated"] {
        fs::create_dir(dir.join(subdir)).unwrap();
        let pixels = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 64, 32, 255]));
        pixels.save(dir.join(subdir).join("008.png")).unwrap();
    }
}

fn editor(script: &Path, dir: &Path) {
    assert!(script.is_absolute() && script.is_file());
    assert!(Path::new("kit/Project/Saved/Hitshop/.hitshop-lock").is_dir());
    let request = read(&dir.join("request.json"));
    match script.file_stem().unwrap().to_str().unwrap() {
        "play" => {
            let plan = &request["play"];
            assert_eq!(
                plan["players"][0]["cards"][0],
                json!({
                    "first":1, "last":2, "buttons":["ATTACK"], "stick":[48,-47]
                })
            );
            assert_eq!(plan["players"][1]["cards"][0]["buttons"], json!(["SHIELD"]));
            assert_eq!(plan["origin"], 241);
            let miss = Path::new("miss").is_file();
            let second = if Path::new("gap").is_file() { 243 } else { 242 };
            write(
                &dir.join("trace.json"),
                &json!([
                    {"frame":1,"sim_tick":241,"attack":"FTILT"},
                    {"frame":2,"sim_tick":second,"p2.damage":if miss { 0 } else { 9 }}
                ]),
            );
            let shots = &request["stills"];
            if !shots["frames"].as_array().unwrap().is_empty() {
                assert_eq!(shots["frames"], json!([2]));
                assert_eq!(shots["hitboxes"], true);
                assert_eq!(shots["hurtboxes"], true);
                fs::create_dir(dir.join("stills")).unwrap();
                image::RgbaImage::from_pixel(24, 16, image::Rgba([1, 2, 3, 255]))
                    .save(dir.join("stills/002.png"))
                    .unwrap();
            }
            write(
                &dir.join("capture.json"),
                &json!({
                    "adapter":"workshop-cpu", "origin":241, "frames":2,
                    "players":request["case"]["players"], "build":plan["build"], "stills":shots
                }),
            );
        }
        "kit" => {
            assert!(
                request["namespace"]
                    .as_str()
                    .unwrap()
                    .starts_with("/Game/HitshopScratch/")
            );
            let mut samples =
                json!([{"Base":[0,0,0],"Hand":[0,0,1]},{"Base":[0,0,0],"Hand":[0,1,1]}]);
            if Path::new("late").is_file() {
                samples[1]["Hand"] = json!([0, 0, 1]);
            }
            write(
                &dir.join("kit.json"),
                &json!({"namespace":request["namespace"],"bones":["Base","Hand"],"intervals":1,"seconds":1./60.,"samples":samples}),
            );
        }
        "isolate" if request["kind"] == "pose" => {
            assert_eq!(request["first_frame"], 0);
            assert_eq!(request["last_frame"], 0);
            assert_eq!(request["slot"], "grounded_animation");
            let clear = [0_f32, 0., 0., 1.].map(f32::to_le_bytes).concat();
            let mut raw = clear.repeat(512 * 320);
            raw[0..4].copy_from_slice(&1_f32.to_le_bytes());
            raw[12..16].copy_from_slice(&0_f32.to_le_bytes());
            fs::write(dir.join("0000.f32"), &raw).unwrap();
            fs::write(dir.join("layer-0000.f32"), clear.repeat(512 * 320)).unwrap();
            write(
                &dir.join("isolate.json"),
                &json!({"preview":{
                    "clip":"Test","frames":1,"seconds":1./60.,"shapes":[],"positions":{},
                    "windows":[{"key":"Start","next":"","length":1,"start":0,"span":1,"boxes":[]}]
                }}),
            );
        }
        "isolate" => {
            assert_eq!(request["first_frame"], 0);
            assert_eq!(request["last_frame"], 1);
            fs::write(dir.join("0000.f32"), vec![0; 256 * 256 * 3 * 4]).unwrap();
            fs::write(
                dir.join("0001.f32"),
                1f32.to_le_bytes().repeat(256 * 256 * 3),
            )
            .unwrap();
            write(&dir.join("isolate.json"), &json!({"active":{"1":true}}));
        }
        "observe" => {
            if request["observe"]["players"][0] == "Absent" {
                fs::write(dir.join("error.txt"), "Expected one player named Absent").unwrap();
                std::process::exit(1);
            }
            fs::copy("characters/alpha/traces/jab.json", dir.join("trace.json")).unwrap();
            write(
                &dir.join("capture.json"),
                &json!({"adapter":"manual-pie","build":request["observe"]["build"]}),
            );
        }
        _ => panic!("unexpected editor mode"),
    }
}

fn install(fork: &Fork, extra: &str) {
    let executable = serde_json::to_string(&env::current_exe().unwrap()).unwrap();
    let config = format!(
        "blender = {executable}\n{}",
        extra.replace("$EXE", &executable)
    );
    fork.write(".local/config.toml", config);
    fork.write("kit/Project/Rivals2.uproject", "{}");
}

fn playback() {
    let fork = Fork::new();
    install(&fork, "kit='kit'\ngui_runner=[$EXE,'editor']");
    fork.write("characters/alpha/character.toml",
        "id='alpha'\nmod=123\n[play]\ndata='/Game/ModContent/123/UnrealAssets/CD_Test'\npalette='Mod_123_Test'");
    const PLAY: &str = "characters/alpha/cases/tilt.toml";
    let doc = r#"frames=2
players=["alpha","alpha"]
[[input]]
frame=1
hold=2
stick=[0.5,-0.5]
buttons=["attack"]
[[input]]
frame=1
player=2
buttons=["shield"]
[[at]]
frame=1
attack="FTILT"
[[at]]
frame=2
"p2.damage"=9
"#;
    fork.write(PLAY, doc);
    assert_eq!(fork.run(2, &["capture", PLAY])["status"], "blocked");
    let source = "kit/Project/Content/ModContent/123/Scripts/Test.lua";
    fork.write(source, "test");
    fork.write(
        "kit/Project/Content/ModContent/123/UnrealAssets/asset",
        "sample",
    );
    let run = fork.run(
        0,
        &[
            "capture",
            PLAY,
            "--frames",
            "2",
            "--hitboxes",
            "--hurtboxes",
        ],
    );
    let folder = run["folder"].as_str().unwrap();
    assert!(fork.path(run["strip"].as_str().unwrap()).is_file());
    assert_eq!(run["mode"], "live");
    assert_eq!(fork.run(0, &["finish", folder]), run);
    let receipt = format!("{folder}/capture.json");
    let original = fork.json(&receipt);
    let mut wrong = original.clone();
    wrong["stills"]["hurtboxes"] = json!(false);
    fork.write(&receipt, wrong.to_string());
    assert!(
        fork.run(2, &["finish", folder])["reason"]
            .as_str()
            .unwrap()
            .contains("receipt")
    );
    fork.write(&receipt, original.to_string());
    let batch = fork.run(0, &["sweep"]);
    assert_eq!(batch["results"].as_array().unwrap().len(), 1);
    assert_eq!(batch["results"][0]["move"], "tilt");
    fork.write("miss", "");
    assert_eq!(fork.run(1, &["capture", PLAY])["failures"][0]["frame"], 2);
    fork.write("gap", "");
    assert!(
        fork.run(2, &["capture", PLAY])["reason"]
            .as_str()
            .unwrap()
            .contains("simulation tick")
    );
    fork.write(source, "different");
    assert_eq!(fork.run(2, &["finish", folder])["status"], "stale");
    fork.write(PLAY, doc.replace("0.5,-0.5", "0.53,-0.5"));
    assert!(
        fork.run(2, &["capture", PLAY])["reason"]
            .as_str()
            .unwrap()
            .contains("0.05")
    );
    for frames in ["0", "2,1", "1,1", "3"] {
        assert_eq!(
            fork.run(2, &["capture", PLAY, "--frames", frames])["status"],
            "error"
        );
    }
    for invalid in [
        doc.replace(r#"["alpha","alpha"]"#, r#"["alpha"]"#),
        doc.replace(r#"["alpha","alpha"]"#, r#"["alpha","unlisted"]"#),
        format!("seed=1\n{doc}"),
        format!("facing='left'\n{doc}"),
    ] {
        fork.write(PLAY, invalid);
        assert_eq!(fork.run(2, &["capture", PLAY])["status"], "error");
    }
}

fn build(fork: &Fork) -> Value {
    fork.run(0, &["build", "alpha"])["results"][0].clone()
}

fn cache() {
    let fork = Fork::new();
    install(&fork, "");
    let first = build(&fork);
    let second = build(&fork);
    assert_eq!(first["run"], second["run"]);
    assert_eq!(second["cached"], true);
    let folder = fork.path(first["folder"].as_str().unwrap());
    let trace = read(&folder.join("trace.json"));
    assert_eq!(
        trace[1],
        json!({"frame":2,"clip_frame":1,"position_error_cm":0.,"rotation_error_deg":0.})
    );
    assert!(first["outputs"]["trace.json"].is_string());
    fs::remove_file(folder.join("clip.fbx")).unwrap();
    let repaired = build(&fork);
    assert_ne!(first["run"], repaired["run"]);
    assert_eq!(repaired["outputs"], first["outputs"]);
    #[cfg(unix)]
    {
        assert_eq!(repaired["cached"], true);
        assert_eq!(
            fork.run(0, &["cache", "list"])["entries"][0]["key"],
            first["cache_key"]
        );
        assert!(
            !fork
                .path(repaired["folder"].as_str().unwrap())
                .join("export.log")
                .exists()
        );
    }
    let folder = fork.path(repaired["folder"].as_str().unwrap());
    fs::write(folder.join("mesh.fbx"), "corrupt").unwrap();
    let good = build(&fork);
    assert_ne!(good["run"], repaired["run"]);
    fork.rig("Fail");
    let failed = fork.run(2, &["build", "alpha"]);
    assert!(
        failed["results"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("export failed")
    );
    assert_eq!(fork.json(POINTER)["run"], good["run"]);
    fork.rig("Changing");
    assert_eq!(
        fork.run(1, &["build", "alpha"])["results"][0]["status"],
        "stale"
    );
    assert_eq!(fork.json(POINTER)["run"], good["run"]);
    fork.rig("new");
    let next = build(&fork);
    assert_ne!(
        next["inputs"]["shared/jab.toml"],
        first["inputs"]["shared/jab.toml"]
    );
    assert_eq!(next["cached"], false);
    assert_ne!(next["outputs"]["clip.fbx"], first["outputs"]["clip.fbx"]);
}

fn kit() {
    let fork = Fork::new();
    install(&fork, "kit='kit'\neditor_runner=[$EXE,'editor']");
    let initial = build(&fork);
    let forced = fork.run(0, &["build", "--force"]);
    assert_ne!(initial["run"], forced["results"][0]["run"]);
    assert_eq!(fork.run(0, &["drill"])["results"][0]["status"], "pass");
    let good = fork.run(0, &["build", "--kit"]);
    let row = &good["results"][0];
    assert_eq!(row["kit"]["status"], "pass");
    let recheck = fork.run(0, &["kit-check", row["folder"].as_str().unwrap()]);
    assert_eq!(recheck, row["kit"]);
    let offline = build(&fork);
    assert_eq!(offline["cached"], true);
    assert!(offline.get("kit").is_none());
    assert_eq!(fork.json(POINTER)["kit"], row["kit"]);
    fork.write("late", "");
    let bad = fork.run(1, &["build", "--kit"]);
    assert_eq!(bad["results"][0]["kit"]["worst_cm"], json!([1., "Hand", 2]));
    assert_eq!(fork.json(POINTER)["run"], row["run"]);
}

fn capture() {
    let fork = Fork::new();
    install(&fork, "runtime=[$EXE,'runtime']");
    let dir = fork.path("characters/alpha/references/jab");
    fs::create_dir_all(&dir).unwrap();
    image::RgbaImage::new(8, 8)
        .save(dir.join("008.png"))
        .unwrap();
    let row = fork.run(0, &["capture", CASE]);
    assert_eq!(row["mode"], "live");
    assert_eq!(row["capture"]["adapter"], "rust-test");
    let folder = row["folder"].as_str().unwrap();
    let report = fork.json(&format!("{folder}/report.json"));
    assert_eq!(report["verdict"]["status"], "pass");
    assert_eq!(report["layer"], true);
    assert_eq!(report["first_change"], 8);
    assert_eq!(fork.run(0, &["finish", folder]), row);
    assert_eq!(
        fork.run(0, &["sweep", "--jobs", "2"])["results"][0]["mode"],
        "live"
    );
    fork.write(
        &format!("{folder}/capture.json"),
        r#"{"adapter":"missing-build"}"#,
    );
    assert_eq!(fork.run(2, &["finish", folder])["status"], "error");
    fs::create_dir(fork.path(".local/runtime/.hitshop-lock")).unwrap();
    assert_eq!(fork.run(2, &["capture", CASE])["status"], "blocked");
    assert!(fork.path(".local/runtime/.hitshop-lock").is_dir());
}

fn manual() {
    let fork = Fork::new();
    install(&fork, "kit='kit'");
    fork.write(
        "characters/alpha/character.toml",
        "id='alpha'\n[observe]\nplayers=['Alpha']\nbuild='test'",
    );
    let blocked = fork.run(2, &["capture", CASE]);
    let why = blocked["reason"].as_str().unwrap();
    let (_, folder) = why.rsplit_once("hitshop finish ").unwrap();
    assert!(fork.path(folder).join("run_in_editor.py").is_file());
    assert!(fork.path(folder).join("observe.py").is_file());
    fs::copy(
        fork.path("characters/alpha/traces/jab.json"),
        fork.path(folder).join("trace.json"),
    )
    .unwrap();
    fork.write(
        &format!("{folder}/capture.json"),
        r#"{"adapter":"test","build":"new"}"#,
    );
    assert_eq!(fork.run(0, &["finish", folder])["status"], "pass");
    fork.write("characters/alpha/changed", "different input");
    assert_eq!(fork.run(2, &["finish", folder])["status"], "stale");
    fork.write(&format!("{folder}/error.txt"), "capture was interrupted");
    assert_eq!(fork.run(2, &["finish", folder])["status"], "blocked");
}

fn gui() {
    let fork = Fork::new();
    install(&fork, "kit='kit'\ngui_runner=[$EXE,'editor']");
    fork.write(
        "characters/alpha/character.toml",
        "id='alpha'\n[observe]\nplayers=['Alpha']\nbuild='gui'",
    );
    assert_eq!(fork.run(0, &["capture", CASE])["capture"]["build"], "gui");
    fork.write(
        "characters/alpha/character.toml",
        "id='alpha'\n[observe]\nplayers=['Absent']\nbuild='gui'",
    );
    assert_eq!(
        fork.run(2, &["capture", CASE]),
        json!({"status":"blocked","reason":"Expected one player named Absent"})
    );
    fork.write(
        EFFECT,
        "frames=[1]\nmode='onset'\nmesh='/Game/TestMesh'\nanimation='/Game/TestMotion'",
    );
    let r = fork.run(0, &["isolate", EFFECT]);
    assert_eq!(r["first"], 1);
    assert_eq!(r["peak"], 65536);
    let folder = r["folder"].as_str().unwrap();
    assert_eq!(fork.run(0, &["finish", folder]), r);
    assert_eq!(
        fork.run(2, &["finish", "characters/alpha/cases/jab.toml"])["status"],
        "error"
    );
}

fn default_build() {
    let fork = Fork::new();
    install(&fork, "");
    fork.write(
        "characters/other/character.toml",
        "id='other'\nmanual_build=true\nrig='jab.toml'\nshared=['jab.toml']",
    );
    fork.write("characters/plain/character.toml", "id='plain'");
    for command in ["build", "drill"] {
        let result = fork.run(0, &[command, "--jobs", "2"]);
        assert_eq!(result["results"].as_array().unwrap().len(), 1);
        assert_eq!(result["results"][0]["character"], "alpha");
    }
    assert_eq!(
        fork.run(0, &["build", "other"])["results"][0]["character"],
        "other"
    );
    assert_eq!(
        fork.run(2, &["build", "plain"])["results"][0]["status"],
        "blocked"
    );
}

fn preview() {
    let fork = Fork::new();
    install(&fork, "kit='kit'\ngui_runner=[$EXE,'editor']");
    fork.write(
        "characters/alpha/character.toml",
        r#"
        id="alpha"
        [poses.jab]
        attack="/Game/Attack"
        mesh="/Game/Mesh"
        layer_mesh="/Game/Layer"
        layer_animation="/Game/Swipe"
        width_cm=512
        center_cm=[0,100]
    "#,
    );
    fork.write(
        CASE,
        "frames=1\n[[at]]\nframe=1\nvisible=false\nhit=false\nwindow='Start'",
    );
    let r = fork.run(0, &["pose", CASE]);
    assert_eq!(r["mode"], "pose");
    let folder = r["folder"].as_str().unwrap();
    let run = fork.path(folder);
    let photo = image::open(run.join("images/001.png"))
        .unwrap()
        .into_rgba8();
    assert_eq!(photo[(0, 0)].0, [255, 0, 0, 255]);
    assert_eq!(photo[(256, 50)].0, [110, 101, 207, 255]);
    let report = read(&run.join("report.json"));
    assert_eq!(report["frames"][0]["sample"]["lit_pixels"], 0);
    assert_eq!(report["single"], true);
    assert_eq!(report["layer"], true);
    assert_eq!(fork.run(0, &["finish", folder]), r);
    fs::write(run.join("0000.f32"), [0; 12]).unwrap();
    let invalid = fork.run(2, &["finish", folder]);
    assert!(invalid["reason"].as_str().unwrap().contains("dimensions"));
    fork.write(CASE, "frames=1\n[[at]]\nframe=1\nhit=true");
    let stale = fork.run(2, &["finish", folder]);
    assert!(
        stale["reason"]
            .as_str()
            .unwrap()
            .contains("changed during capture")
    );
    fork.write(
        EFFECT,
        "kind='pose'\nframes=[1]\nmesh='test'\nanimation='sample'",
    );
    assert_eq!(fork.run(2, &["isolate", EFFECT])["status"], "error");
}

fn bad_exports() {
    let fork = Fork::new();
    install(&fork, "");
    for (action, reason) in [
        ("Rotate", "turned"),
        ("Move", "moved"),
        ("Root", "one root"),
        ("Rate", "60 Hz"),
        ("Short", "length"),
        ("NoSkin", "skin binding"),
        ("Missing", "names"),
        ("Unweighted", "Unweighted"),
    ] {
        fork.rig(action);
        let result = fork.run(2, &["build", "--force"]);
        assert!(
            result["results"][0]["reason"]
                .as_str()
                .unwrap()
                .contains(reason),
            "{result}"
        );
        assert!(!fork.path(POINTER).exists());
    }
}
