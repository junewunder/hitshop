# Recording a move

Use `test` to check a saved recording and `capture` to make a new one. A live run needs the Mod Kit or a [custom runner](#custom-runner). Hitshop never substitutes a saved trace for missing live evidence.

## Play an input case

1. Make a disposable copy of the Mod Kit. [Install the Workshop examples](examples.md#recapture-a-workshop-example) in that copy. Set `kit` in [local settings](build.md) to the directory containing its `Project` folder. Leave `runtime` unset.
2. Open **Training Room** in the test editor. Leave Play in Editor stopped. Use a local single-process session with a server and a rendering viewport. The examples were tested with DX11 and `-UseFixedTimeStep -FPS=60`.
3. Run a case from the checkout. This one needs both Lua Clairen and Armando.

```sh
hitshop capture characters/clairen/cases/tipper_hit.toml
```

Without a [GUI launcher](#launcher-contract), Hitshop prints a path to `run_in_editor.py`. Run that file with **Execute Python Script** in your test editor. Wait for Play in Editor to stop and for `capture.json` or `error.txt` to appear in the run folder. Run the printed `hitshop finish` command. With a launcher, the original command waits for the result. Use `hitshop sweep clairen` to play all four of Clairen’s input cases, or `hitshop sweep` for all seven. Use a launcher for batch runs.

### What the Kit does

The [case](../characters/clairen/cases/tipper_hit.toml) names the players in controller order. Each needs a Workshop ID and a `[play]` table like [Armando’s](../characters/armando/character.toml). Player 1 owns the case. List other projects under `depends` so a change to the opponent also invalidates the test.

```toml
id = "armando"
mod = "3607712286"

[play]
data = "/Game/ModContent/3607712286/UnrealAssets/CD_Armando"
palette = "Mod_3607712286_CS_Arm_Default_Neutral"
```

Hitshop compiles the input rows in Rust. In the Kit, the bridge loads a temporary copy of each Workshop Lua script with a level-zero CPU hook. It writes the specified buttons and stick to the controller history. The Kit chooses the move, advances the simulation and resolves contact. The bridge restores the script paths and player settings in memory and deletes the temporary files as soon as the match has loaded. It never saves an asset or patches the editor binary.

The bridge steps the server one tick at a time. Case frame 1 is gameplay tick 241, after the countdown. It records `state`, `state_frame`, `attack`, `window`, `window_frame`, `clip_frame`, position, velocity, facing, grounded state, damage, hitstun, hitpause and shield health. State and window timers start at zero. Use `"p2.state"` or `"p3.damage"` to check another player. See [case syntax](cases.md#what-a-frame-means).

Each run writes a new `trace.json`, a `capture.json` receipt and a `result.json` verdict. A missing or repeated tick blocks the run. A change to the inputs or installed scripts and assets during recording makes the result stale. The build digest covers the players’ `Scripts` and `UnrealAssets` directories. It does not identify the Kit version.

The built-in runner targets Workshop Lua characters in the Training Room’s default starting positions. It supports one to three players. The supplied cases exercise one and two. Sticks use 0.05 steps. Held buttons combine, and the last active stick row wins. CPU input can differ from a physical controller for hard presses, jumps, ledges and directional influence. Use a custom runner for base cast opponents, other starting states or event hooks such as sound and effect spawns.

### Save frames from the match

```sh
hitshop capture characters/clairen/cases/tipper_hit.toml --frames 37,38,39 --hitboxes --hurtboxes
```

Choose up to six case frames in ascending order. The Kit takes the pictures on the selected server ticks. Use either flag alone to see just attack volumes or just the characters’ hurtboxes. Omit both for the normal view. The separate switches rely on the Kit’s debug mesh ordering. Keep the viewport visible and unobstructed. The full PNGs go in `stills/` and the labeled strip goes in `strip.png`. Inspect screenshots before sharing.

## Preview an attack outside play

Use `hitshop pose characters/clairen/cases/ftilt.toml` in a lit editor level with Play in Editor stopped. See [the example installation steps](examples.md#recapture-a-workshop-example). The script loads the attack, places temporary actors in front of an orthographic camera and returns the windows, attachments and render samples. It leaves the level and assets unsaved.

For your own project, add a table named after the move in `character.toml`. This example reads the grounded animation from the attack. Set `slot = "aerial_animation"` for an aerial clip.

```toml
[poses.jab]
attack = "/Game/ModContent/123/UnrealAssets/Attacks/ATT_Spring_Jab"
mesh = "/Game/ModContent/123/UnrealAssets/Skins/SK_Spring"
width_cm = 560
center_cm = [75, 110]
```

- The [orthographic width](https://dev.epicgames.com/documentation/en-us/unreal-engine/orthographic-camera-in-unreal-engine) covers 512 pixels. The height is 320 pixels. The camera center is in X and Z centimeters relative to the character origin. Positive X points right and positive Z points up. The grid has one numbered line every 100 cm.
- A skeletal clip must play consecutive frames at 60 Hz, starting at clip frame 0. Add `layer_mesh` and `layer_animation` together to sample a synchronized effect separately. For Paper2D, replace `mesh` with `flipbook` and add a positive `scale`. Each window advances through its own range of sprite frames.
- Hitshop follows the next-window links from the first window for the number of frames in the case, up to 601. Within a window, the start is inclusive and the end is exclusive. A [hitbox with zero length](https://rivals2.com/workshop/knowledge-base/miscellaneous/how-to-make-a-rivals-2-attack/) stays active for the rest of its window.
- A pose sample sets `hit` when at least one scheduled hitbox is active. `reach_cm` is the rightmost edge including the radius and any sweep. The preview supports fixed offsets at the origin and direct bone or socket attachments. It rejects offset bones, manual interpolation, retimed skeletal clips and loops it would need to traverse.
- The editor returns linear RGBA samples with inverse opacity. Hitshop adds the grid, saves the poses and checks any isolated layer over black. For a manual run, execute the script printed by the CLI, wait for `isolate.json` and run the printed `finish` command. The manifest and case must still match the request.

The preview reads the authored windows directly. Use a playtest to check inputs, script branches, collisions, hitpause or damage.

## Play in Editor observation (experimental)

With `kit` configured in [local settings](build.md), put an observation table in the character manifest. Supply the exact character names that the editor reports, in player order, and your own build identifier.

```toml
[observe]
players = ["Spring"]
build = "spring-local-7"
lead = 120
```

Start a playtest, then run `hitshop capture characters/spring/cases/jab.toml`. Without a GUI launcher the command stops and prints a script path. Use the editor's Execute Python Script action to run that file on the same machine. Play the move yourself. Once it finishes, run the printed `hitshop finish` command. On Wine, use a launcher that translates host paths.

This observer assumes the highest numbered PIE world contains the server. It starts after the configured lead in simulation ticks. It reads position, velocity, grounded state, state and attack codes, facing, hitpause, shield, hurtbox state, window, clip name and clip position. State and attack codes are strings. Clip position is the entity’s animation time in seconds multiplied by 60. It can be fractional. Each player name must match exactly one entity. Recording can miss simulation ticks when the editor falls behind. Any missing tick blocks the case. The build label is supplied by you. The observer does not play input cards, infer hitboxes or capture screenshots. Use an [input case](#play-an-input-case) to automate Workshop controls. Local smoke tests captured 60 consecutive ticks with one player and 24 with two players in a fixed-step editor.

## Export inputs for TASMaster

Run `hitshop inputs characters/clairen/cases/tipper_hit.toml P1_PALETTE P2_PALETTE` with the palette asset names from your project in player order. The command writes a version 1 `.tas.json` file under `out/inputs`. Load it through the Mod Kit’s TASMaster tab. The first case frame maps to TAS frame 120 by default. Pass `--start` to change it.

Each player needs at least one input. Supported buttons are attack, special, strong, grab, jump, parry and shield. A stick is a pair of controller values from −1 to 1. For simultaneous buttons, put them on one row. Overlapping holds on the same controller are refused. This export has unit tests but hasn't been played through the TASMaster UI. Verify your controller mapping and capture origin before comparing the result with a case.

## Custom runner

A configured runner takes precedence over the built-in player and observer. Set `runtime = ["/absolute/path/to/runner"]` in `.local/config.toml`. Hitshop appends a fresh absolute run directory to that argument list. The runner reads `request.json`, which includes the character, move, parsed case, inputs and source digests. Start from a known state, deliver the case inputs and write these files before returning zero.

| File | Contents |
| --- | --- |
| `trace.json` | [Samples](cases.md), one per simulation tick |
| `capture.json` | Required `adapter` and `build` identifiers. Include opponent build, camera, seed and facing when applicable |
| `images/008.png` | Optional full frames, paired by number with the character's reference directory |
| `isolated/008.png` | Optional synchronized effect layer |

Use `hitshop sweep spring` for all of Spring's cases. Without a runner, an input case or a configured observer, live commands report a blocker. Recorded replays cannot satisfy a live run. Hitshop serializes Kit access with a lock under the Kit's Saved folder. Only cooperating Hitshop jobs respect the lock.

## Isolated effects (experimental)

For an effect you authored, add an effect TOML under your character's `effects/` folder. Use this only for a system you have verified uses GPU simulation throughout. Advancing CPU emitters through this API can crash the editor. Save your work first.

```toml
system = "/Game/ModContent/123/UnrealAssets/NS_Spark"
gpu = true
width_cm = 240
frames = [1, 2, 3, 4]
mode = "any"
min_pixels = 8
```

Open a lit level such as the Debug Room in a rendering editor, outside Play in Editor. Run `hitshop isolate characters/spring/effects/spark.toml` and follow the manual script steps above. Hitshop uses a temporary orthographic camera and a show-only actor list. It discards a warmup instance, advances a fresh emitter by N+1 ticks for age N and waits for render ticks before reading the pixels. These ages start at zero, separate from input-relative move frames.

Check a known visible effect and a blank frame before judging a new one. The startup level can produce an **active but dark** result for a mesh that renders correctly in the Debug Room. Some systems also need warmup or an extra render tick. The offline PNG judge and synthetic spark example work without this integration.

For baked effects, use `mesh` and `animation` instead of `system` and `gpu`. Supply asset paths for a skeletal mesh and a clip on the same skeleton. Hitshop samples the clip at N/60 seconds. Adjust `width_cm` to keep the effect in view. For example, this rule expects a dark frame 70 and a visible frame 71.

```toml
mesh = "/Game/ModContent/123/UnrealAssets/SK_Pulse"
animation = "/Game/ModContent/123/UnrealAssets/AN_Pulse"
frames = [71, 72, 73]
mode = "onset"
width_cm = 500
```

The editor works asynchronously. For a manual run, wait for `isolate.json` or `error.txt` in the run directory before running `finish`. A GUI launcher can return as soon as the script registers its callback. Keep the readbacks with the receipt. The editor saves 256 × 256 linear RGB frames as little-endian 32-bit floats (`.f32`). Hitshop converts them to PNGs, subtracts the background for scoring and builds the inspector. `finish` also accepts the older gamma-encoded `.rgb` captures.

## Launcher contract

Use `editor_runner` for headless imports and validation. Use `gui_runner` for scripts in a running editor. Both are local arrays of executable and arguments. Hitshop appends two paths, the Unreal Python script and the run directory. Run the script with those paths as `sys.argv[0]` and `sys.argv[1]` inside the Kit. Translate both for Wine if necessary. Return nonzero on errors. The GUI launcher can return after the observer registers its callback. Hitshop waits for the capture file. Keep account settings, installation paths and launchers outside tracked files.
