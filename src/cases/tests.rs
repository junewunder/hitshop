use super::*;
use crate::files::write;

const DOC: &str = "frames=2\n[[expect]]\nframe=1\nhit=true\n";

fn case() -> Case {
    Case::from_bytes(DOC.as_bytes()).unwrap()
}

#[test]
fn boolean_is_not_a_number() {
    let result = case()
        .judge(&[json!({"frame":1,"hit":1}), json!({"frame":2,"hit":true})])
        .unwrap();
    assert_eq!(
        result["failures"],
        json!([{"field":"hit","frame":1,"expected":true,"observed":1}])
    );
    let c = Case::parse(json!({"frames":1,"at":[{"frame":1,"x":0}]})).unwrap();
    assert_eq!(
        c.judge(&[json!({"frame":1,"x":false})]).unwrap()["status"],
        "fail"
    );
}

#[test]
fn named_state_and_attack_alternatives_keep_observations_exact() {
    let case = Case::parse(json!({"frames":2,
        "expect":[{"frame":1,"state":["Crouch","Stand"],"p2.attack":["Grab","Jab"]}]
    }))
    .unwrap();
    let mut trace = [
        json!({"frame":1,"state":"Crouch","p2.attack":"Grab"}),
        json!({"frame":2,"state":"Stand","p2.attack":"Jab"}),
    ];
    assert_eq!(case.judge(&trace).unwrap()["status"], "pass");
    trace[1]["state"] = json!("Dash");
    let miss = case.judge(&trace).unwrap();
    assert_eq!(miss["failures"][0]["expected"], json!(["Crouch", "Stand"]));
    assert_eq!(miss["failures"][0]["observed"], "Dash");
    for (key, invalid) in [
        ("state", json!([])),
        ("attack", json!(["Grab", 0])),
        ("x", json!(["1", "2"])),
    ] {
        assert!(Case::parse(json!({"frames":1,"at":[{"frame":1,key:invalid}]})).is_err());
    }
}

#[test]
fn missing_sample_blocks_even_with_other_failures() {
    let result = case().judge(&[json!({"frame":1,"hit":false})]).unwrap();
    assert_eq!(result["status"], "blocked");
    assert_eq!(result["missing"], json!([2]));
    assert_eq!(result["failures"][0]["frame"], 1);
}

#[test]
fn duplicate_and_out_of_range_ticks_are_invalid() {
    for trace in [
        json!([{"frame":1},{"frame":1}]),
        json!([{"frame":3}]),
        json!([{"frame":0}]),
        json!([{"frame":true}]),
        json!([{"frame":1.0}]),
        json!([{}]),
        json!([1]),
    ] {
        assert!(case().judge(trace.as_array().unwrap()).is_err(), "{trace}");
    }
}

#[test]
fn reject_bad_case() {
    for extra in [
        "tol=-1",
        "tol=nan",
        "x=inf",
        "hitt=true",
        "to=2",
        "hit=1",
        "[[at]]\nframe=3\nx=1",
        "[[input]]\nframe=1\nhold=3",
        "[[input]]\nframe=1\nhold=0",
        "[[input]]\nframe=1\nstick=[2,0]",
        "[[input]]\nframe=1\nstick=[0]",
        "[[input]]\nframe=1\nplayer=4",
        "[[input]]\nframe=1\nbuttons=[1]",
        "[[input]]\nframe=1\nbuton='B'",
        "[[expect]]\nframe=1\nhit=false",
        "[[at]]\nframe=1\n\"p4.damage\"=8",
        "[[at]]\nframe=1\ntol=1",
    ] {
        assert!(
            Case::from_bytes(format!("{DOC}{extra}").as_bytes()).is_err(),
            "{extra}"
        );
    }
    for doc in [
        "frames=1",
        "frames=0\n[[at]]\nframe=1\nx=0",
        "unknown=true\nframes=2",
        "frames=36001\n[[at]]\nframe=1\nx=1",
        "frames=1\nexpect=true",
    ] {
        assert!(Case::from_bytes(doc.as_bytes()).is_err(), "{doc}");
    }
    assert!(Case::from_bytes(format!("fps=30\n{DOC}").as_bytes()).is_err());
}

#[test]
fn interaction_and_tolerance_at_the_boundary() {
    let doc = format!("{DOC}[[at]]\nframe=2\n\"p2.damage\"=5\n\"p3.shield\"=6\ntol=0.25");
    let case = Case::from_bytes(doc.as_bytes()).unwrap();
    let mut trace = [
        json!({"frame":1,"hit":true}),
        json!({"frame":2,"hit":true,"p2.damage":5.25,"p3.shield":6}),
    ];
    assert_eq!(case.judge(&trace).unwrap()["status"], "pass");
    trace[1]["p2.damage"] = json!(5.26);
    assert_eq!(case.judge(&trace).unwrap()["status"], "fail");
}

#[test]
fn spans_replace_fields_and_checkpoints_add_to_a_single_tick() {
    let c = Case::parse(json!({"frames":4,
        "expect":[{"frame":1,"hit":false,"state":"start"},{"frame":2,"x":4}],
        "at":[{"frame":2,"clip_frame":2},{"frame":2,"effect":true}]}))
    .unwrap();
    let mut trace = [
        json!({"frame":4,"x":4}),
        json!({"frame":2,"x":4,"clip_frame":2,"effect":true}),
        json!({"frame":1,"hit":false,"state":"start"}),
        json!({"frame":3,"x":4}),
    ];
    assert_eq!(c.judge(&trace).unwrap()["status"], "pass");
    trace[1].as_object_mut().unwrap().remove("effect");
    trace[0]["x"] = json!(7);
    let result = c.judge(&trace).unwrap();
    assert_eq!(
        result["failures"][0],
        json!({"frame":2,"field":"effect","expected":true,"observed":null})
    );
    assert_eq!(result["failures"][1]["frame"], 4);
    assert_eq!(result["context"], json!([trace[2], trace[1], trace[3]]));
}

#[test]
fn pending_never_passes() {
    let c = Case::from_bytes(format!("pending='still designing'\n{DOC}").as_bytes()).unwrap();
    assert_eq!(
        c.judge(&[json!({"frame":1,"hit":true}), json!({"frame":2,"hit":true})])
            .unwrap()["status"],
        "pending"
    );
    assert_eq!(c.judge(&[]).unwrap()["status"], "pending");
}

#[test]
fn missing_trace_and_stale_recorded_evidence() {
    let tmp = tempfile::tempdir().unwrap();
    let doc = tmp.path().join("cases/move.toml");
    let trace = tmp.path().join("traces/move.json");
    fs::create_dir(doc.parent().unwrap()).unwrap();
    fs::create_dir(trace.parent().unwrap()).unwrap();
    fs::write(&doc, DOC).unwrap();
    assert_eq!(replay(&doc, None).unwrap()["status"], "untested");
    write(
        &trace,
        &json!([{"frame":1,"hit":true},{"frame":2,"hit":true}]),
    )
    .unwrap();
    let row = replay(&doc, None).unwrap();
    assert_eq!(row["status"], "pass");
    let meta = trace.with_extension("meta.json");
    write(&meta, &json!({"case":"old"})).unwrap();
    assert_eq!(replay(&doc, Some(&trace)).unwrap()["status"], "stale");
    write(&meta, &json!({"case":row["case"],"trace":row["trace"]})).unwrap();
    assert_eq!(replay(&doc, None).unwrap()["status"], "pass");
    fs::write(&doc, format!("{DOC}\n")).unwrap();
    assert_eq!(replay(&doc, None).unwrap()["status"], "stale");
    fs::write(&doc, DOC).unwrap();
    fs::write(&trace, format!("{}\n", fs::read_to_string(&trace).unwrap())).unwrap();
    assert_eq!(replay(&doc, None).unwrap()["status"], "stale");
}
