use super::*;

fn camera() -> Setup {
    serde_json::from_value(json!({"attack":"/Game/Test","mesh":"/Game/Mesh",
        "width_cm":512, "center_cm":[0,100]}))
    .unwrap()
}

fn readback() -> Readback {
    serde_json::from_value(json!({
        "clip":"Test", "frames":4, "seconds":4./60.,
        "windows":[
          {"key":"Start","next":"Swing","length":1,"start":0,"span":1,"boxes":[]},
          {"key":"Swing","next":"End","length":3,"start":1,"span":3,"boxes":[
             {"name":"Hand","start":0,"length":2},
             {"name":"Foot","start":1,"length":0}]},
          {"key":"End","next":"","length":1,"start":4,"span":1,"boxes":[]}],
        "shapes":[
          {"name":"Hand","bone":"Wrist","offset":[0,0,0],"offset_bone":"None","radius":30,
           "current_frame":false,"interpolation":"NONE","hit_response":"HIT","special_effect":"NONE","projectile_interaction":"DEFAULT"},
          {"name":"Foot","bone":"Root","offset":[20,0,35],"offset_bone":"None","radius":15,
           "current_frame":true,"interpolation":"NONE","hit_response":"GRAB","special_effect":"NONE","projectile_interaction":"DEFAULT"}],
        "positions":{"0":{"Wrist":[60,100]},"1":{"Wrist":[140,75]},"2":{"Wrist":[80,90]}}
    })).unwrap()
}

#[test]
fn grid_and_projection_use_centimetres_from_the_actor_origin() {
    let mut setup = camera();
    assert_eq!(setup.project([0., 0.]), [256., 260.]);
    assert_eq!(setup.project([100., 100.]), [356., 160.]);
    let pixels = grid(&setup);
    assert_eq!(pixels[(356, 50)], Rgba([110, 101, 207, 255]));
    assert_eq!(pixels[(255, 50)], pixels[(356, 50)]);
    assert_eq!(pixels[(365, 50)], Rgba([47, 40, 101, 255]));
    setup.width_cm = 1024.;
    setup.center_cm = [100., 0.];
    assert_eq!(setup.project([100., 100.]), [256., 110.]);
}

#[test]
fn intervals_and_sweeps_include_the_farthest_endpoint() {
    let setup = camera();
    let mut data = readback();
    let rows = data.trace(&setup, 5).unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r["hitbox_count"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [0, 1, 2, 1, 0]
    );
    assert!(rows[1]["hitboxes"][0].get("from").is_none());
    let hand = &rows[2]["hitboxes"][0];
    assert_eq!(hand["from"]["x_cm"], 140.);
    assert_eq!(hand["x_cm"], 80.);
    assert_eq!(hand["x"], 336.);
    assert_eq!(rows[2]["reach_cm"], 170.);
    assert_eq!(rows[3]["reach_cm"], 35.);
    assert_eq!(rows[3]["hitboxes"][0]["hit_response"], "GRAB");
    assert!(rows[4].get("reach_cm").is_none());
    data.shapes[0].interpolation = "AUTO".into();
    assert_eq!(
        data.trace(&setup, 2).unwrap()[1]["hitboxes"][0]["from"]["x_cm"],
        60.
    );
    data.shapes[0].current_frame = true;
    let rows = data.trace(&setup, 3).unwrap();
    assert!(rows[2]["hitboxes"][0].get("from").is_none());
    assert_eq!(rows[2]["reach_cm"], 110.);
}

#[test]
fn sprite_keys_follow_the_authored_window_rate() {
    let mut setup = camera();
    let mut data = readback();
    data.windows[0].length = 5;
    data.windows[0].span = 2;
    assert!(data.trace(&setup, 5).is_err());
    setup.mesh = None;
    setup.flipbook = Some("/Game/Sprites".into());
    assert!(setup.request(5).is_err());
    setup.scale = Some(2.5);
    assert_eq!(setup.request(5).unwrap()["last_frame"], 4);
    let rows = data.trace(&setup, 5).unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r["clip_frame"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [0, 0, 0, 1, 1]
    );
    setup.layer_mesh = Some("/Game/Layer".into());
    assert!(setup.request(5).is_err());
}

#[test]
fn reject_unsupported_routes_attachments_and_camera_settings() {
    let mut setup = camera();
    assert!(setup.request(602).is_err());
    let mut data = readback();
    assert!(data.trace(&setup, 6).is_err());
    data.windows[0].next = "Start".into();
    assert!(data.trace(&setup, 2).is_err());
    let mut data = readback();
    data.shapes[0].offset[0] = 5.;
    assert!(data.trace(&setup, 2).is_err());
    data.shapes[0].offset[0] = 0.;
    data.positions.clear();
    assert!(data.trace(&setup, 2).is_err());
    let mut data = readback();
    data.seconds = Some(1.);
    assert!(data.trace(&setup, 1).is_err());
    setup.width_cm = 0.;
    assert!(setup.request(5).is_err());
}
