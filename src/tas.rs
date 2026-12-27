use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::path::Path;

use crate::{
    cases::Case,
    files::{output, relative, stem, write},
};

pub(crate) fn button(name: &str) -> Result<&'static str> {
    Ok(match name {
        "attack" | "A" => "A",
        "strong" | "B" => "B",
        "jump" | "Y" => "Y",
        "special" | "X" => "X",
        "grab" | "RB" => "RB",
        "parry" | "LB" => "LB",
        "shield" | "LT" => "LT",
        _ => bail!("unknown button {name}"),
    })
}

pub fn script(case: &Case, palettes: &[String], start: u32) -> Result<Value> {
    ensure!(
        (1..=3).contains(&palettes.len()) && palettes.iter().all(|p| !p.trim().is_empty()),
        "give one to three palette IDs in player order"
    );
    let mut cards = vec![Vec::new(); palettes.len()];
    let mut ends = [0u64; 3];
    for row in &case.input {
        let i = (row.player - 1) as usize;
        ensure!(i < cards.len(), "missing palette for player {}", row.player);
        let tick = u64::from(start) + u64::from(row.frame) - 1;
        ensure!(
            tick >= ends[i],
            "split overlapping holds into consecutive combined inputs"
        );
        ends[i] = tick + u64::from(row.hold);
        let mut buttons = row
            .buttons
            .iter()
            .map(|b| button(b))
            .collect::<Result<Vec<_>>>()?;
        ensure!(!buttons.is_empty() || row.stick.is_some(), "empty input");
        let shield = buttons.contains(&"LT");
        buttons.retain(|b| *b != "LT");
        let mut card = json!({"startFrame":tick,"kind":"Hold","holdFrames":row.hold,"buttons":buttons,"note":""});
        if shield {
            card["leftTrigger"] = json!(1.0);
        }
        if let Some([x, y]) = row.stick {
            card["bLeftStick"] = json!(true);
            card["leftStick"] = json!({"x":x,"y":y});
        }
        cards[i].push(card);
    }
    let mut players = Vec::new();
    for (i, (id, inputs)) in palettes.iter().zip(cards).enumerate() {
        ensure!(!inputs.is_empty(), "no input for player {}", i + 1);
        players.push(json!({"palette":{"assetName":id},"control":"TAS","cpuLevel":1,"bMuted":false,"inputs":inputs}));
    }
    Ok(json!({"version":1, "setup":{
        "map":"/Game/Maps/GameplayLevels/DebugRoom/DebugRoom.DebugRoom",
        "mode":"Versus","stocks":3,"bDoubles":false,"bTeamAttack":true
    }, "players": players}))
}

pub fn export(root: &Path, path: &Path, palettes: &[String], start: u32) -> Result<Value> {
    let data = script(&Case::load(path)?, palettes, start)?;
    let dest = output(root, &["inputs"])?.join(format!("{}.tas.json", stem(path)?));
    write(&dest, &data)?;
    Ok(json!({"status":"ready", "script":relative(root,&dest)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(input: Value) -> Case {
        Case::parse(json!({"frames":6,"input":input,"at":[{"frame":1,"hit":false}]})).unwrap()
    }

    #[test]
    fn player_timing_sticks_and_triggers() {
        let c = inputs(json!([
            {"frame":2,"buttons":["attack"],"stick":[0.5,0]},
            {"frame":2,"player":2,"buttons":["shield"],"hold":3},
            {"frame":5,"player":2,"buttons":["strong","jump","grab","special","parry"]}
        ]));
        let data = script(&c, &["one".into(), "two".into()], 120).unwrap();
        assert_eq!(data["version"], 1);
        let p1 = &data["players"][0]["inputs"][0];
        let p2 = &data["players"][1]["inputs"];
        assert_eq!(p1["startFrame"], 121);
        assert_eq!(p1["buttons"], json!(["A"]));
        assert_eq!(p1["leftStick"]["x"], 0.5);
        assert_eq!(p2[0]["holdFrames"], 3);
        assert_eq!(p2[0]["leftTrigger"], 1.);
        assert_eq!(p2[1]["buttons"], json!(["B", "Y", "RB", "X", "LB"]));
    }

    #[test]
    fn missing_player_or_overlapping_holds() {
        let first = json!({"frame":1,"buttons":["attack"],"hold":3});
        for other in [
            json!({"frame":1,"player":2,"buttons":["attack"]}),
            json!({"frame":2,"buttons":["attack"]}),
        ] {
            assert!(script(&inputs(json!([first, other])), &["one".into()], 120).is_err());
        }
        let c = inputs(json!([first]));
        assert!(script(&c, &["one".into(), "two".into()], 0).is_err());
        assert!(script(&c, &[" ".into()], 0).is_err());
        for row in [json!({"frame":1}), json!({"frame":1,"buttons":["bad"]})] {
            assert!(script(&inputs(json!([row])), &["one".into()], 0).is_err());
        }
    }
}
