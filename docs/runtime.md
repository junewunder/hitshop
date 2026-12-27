# Recording a move

Start with [an offline case](cases.md). For live evidence choose one of these paths. The adapters use local files and Unreal's Python APIs. They do not install a game modification.

## Play in Editor observation (experimental)

With `kit` configured in [local settings](build.md), put an observation table in the character manifest. Supply the exact character names that the editor reports, in player order, and your own build identifier.

```toml
[observe]
players = ["Spring"]
build = "spring-local-7"
lead = 120
```

Start a playtest, then run `uv run hitshop capture characters/spring/cases/jab.toml`. Without a GUI launcher the command stops and prints a script path. Use the editor's Execute Python Script action to run that file on the same machine. Play the move yourself. Once it finishes, run the printed `hitshop finish` command with `uv run` in front. On Wine, use a launcher that translates host paths.

This observer assumes the highest numbered PIE world contains the server. It starts after the configured lead in simulation ticks. It reads position, velocity, grounded state, state and attack codes, facing and hitpause. Each player name must match exactly one entity. Recording can miss simulation ticks when the editor falls behind. A gap blocks the case. The build label is supplied by you. The observer does not play input cards, infer hitboxes or capture screenshots. Use a custom runner for repeatable inputs or fields beyond those listed. This path still needs testing in a live GUI session.

## Automated capture

Set `runtime = ["/absolute/path/to/runner"]` in `.local/config.toml`. Hitshop appends a fresh absolute run directory to that argument list. The runner reads `request.json`, which includes the character, move, parsed case, inputs and source digests. Start from a known state, deliver the case inputs and write these files before returning zero.

| File | Contents |
| --- | --- |
| `trace.json` | [Samples](cases.md), one per simulation tick |
| `capture.json` | Required `adapter` and `build` identifiers. Include opponent build, camera, seed and facing when applicable |
| `images/008.png` | Optional full frames, paired by number with the character's reference directory |
| `isolated/008.png` | Optional synchronized effect layer |

Use `uv run hitshop sweep spring` for all of Spring's cases. Without a runner or configured observer, live commands report a blocker. Recorded replays cannot satisfy a live run. Hitshop serializes Kit access with a lock under the Kit's Saved folder. Only cooperating Hitshop jobs respect the lock.

## Isolated GPU preview (experimental)

For an effect you authored, add an effect TOML under your character's `effects/` folder. Use this only for a system you have verified uses GPU simulation throughout. Advancing CPU emitters through this API can crash the editor. Save your work first.

```toml
system = "/Game/ModContent/123/UnrealAssets/NS_Spark"
gpu = true
width_cm = 240
frames = [1, 2, 3, 4]
mode = "any"
min_pixels = 8
```

Run `uv run hitshop isolate characters/spring/effects/spark.toml` and follow the manual editor steps above. The script uses a temporary orthographic camera and a show-only actor list. It advances a fresh emitter by N+1 ticks for age N. These ages start at zero, separate from input-relative move frames. A rendering editor is required. Some systems need warmup or an extra render tick. Check against known visible and blank controls before treating a dark capture as a failure. The offline PNG judge and the synthetic spark example work without this integration.

## Launcher contract

Use `editor_runner` for headless imports and validation. Use `gui_runner` for scripts in a running editor. Both are local arrays of executable and arguments. Hitshop appends two paths, the Unreal Python script and the run directory. Run the script with those paths as `sys.argv[0]` and `sys.argv[1]` inside the Kit. Translate both for Wine if necessary. Return nonzero on errors. The GUI launcher can return after the observer registers its callback. Hitshop waits for the capture file. Keep account settings, installation paths and launchers outside tracked files.
