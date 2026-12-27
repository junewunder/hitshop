# Cases and frame evidence

From your fork's root, run `hitshop new spring`. Add `characters/spring/cases/jab.toml` with a small assertion.

```toml
frames = 3
rationale = "The spring should extend for exactly one frame."

[[input]]
frame = 1
buttons = ["attack"]
hold = 1

[[expect]]
frame = 1
hit = false

[[expect]]
frame = 2
hit = true

[[expect]]
frame = 3
hit = false

[[at]]
frame = 2
x = 12
tol = 0.5
```

Save the following as `characters/spring/traces/jab.json` to try a passing replay. Replace it with your own observation when you have one.

```json
[
  {"frame": 1, "hit": false},
  {"frame": 2, "hit": true, "x": 12.3},
  {"frame": 3, "hit": false}
]
```

Run `hitshop test spring`. To try another recording without changing the saved one, run `hitshop test spring --move jab --trace other.json`. Use `hitshop --json test spring` to read all mismatches, hashes and nearby samples.

## What a frame means

Count at 60 Hz from the first input tick, starting at 1. Supply a flat JSON object per frame. A span ends when the next span starts. Each span replaces all fields of the previous one. A checkpoint applies once. Put tolerances on individual rows. A numeric zero and a Boolean false are distinct. Repeated or out-of-range samples are errors. Missing frames block a pass. Missing fields fail their assertions. An empty character or absent trace is untested. A case with a nonempty `pending` value stays pending.

Inputs describe the action to a [runtime adapter](runtime.md). The replay judge checks observations. It cannot establish that the recording came from the declared inputs. For a recording tied to exact files, put their SHA-256 digests in `traces/jab.meta.json` under `case` and `trace`. A mismatch marks it stale. Without that file the result only describes replay against the current case.

An attack can allow more than one state on a tick. For example, `state = ["CROUCH", "CROUCH_STAND"]` accepts either string. The same form works for `attack`. The trace still supplies one observed value. Match the names and capitalization your adapter emits.

Use `player = 2` or `player = 3` on an input row. Sticks take two components in [-1, 1]. Prefix observations and assertions with a quoted key like `"p2.damage"`. The adapter defines the available fields and units. For example, a runner can report the visual rotation in `mesh_turn` and use `item_held`, `item_forward` and `item_up` to check an item’s release and position relative to the fighter. The [field list](../src/cases.rs) includes hitpause, clips, projectiles, sound and effect events. Use a recording to check what the player could see or hear.

## Review a strip

Try `hitshop strip clairen ftilt --frames 7,8,9,12 --boxes` on the saved [Workshop example](examples.md). Choose one to six distinct frame IDs in ascending order. The selected `strip.png` carries the labels and optional hitboxes. The full inspector, numbered contact sheets and source PNGs keep their original pixels. A project with a `[poses.MOVE]` entry can inspect just the reference frames and a matching `layers/MOVE/` directory. Add a candidate directory for a comparison. To supply an isolated layer for the candidate, use `compare --layer`.

Store reference PNGs under `characters/spring/references/jab/` and the new take under `characters/spring/captures/jab/`. Give each PNG a unique trailing frame number. Run `hitshop strip spring jab --open`. For two independent directories use the following command.

```sh
hitshop compare before/ after/ --trace samples.json --layer isolated/ --open
```

The trace and layer are optional. Use a separate take per facing. Match crop, lighting and projection before capturing. The viewer reports gaps and pairs frames by number without shifting, resizing or inferring the simulation tick. Add fields such as `sim_tick`, `clip_frame`, `pose`, `alpha`, `facing` and `capture` to see where a discrepancy first appears. Missing observations remain unknown.

To show a candidate's collision area, include `"hitboxes": [{"x": 255, "y": 114, "radius": 36}]` in the sample for that frame. Use pixels measured from the top-left corner of the image. Add `"from": {"x": 220, "y": 130}` inside the same box for a sweep from the previous center. The **Hitboxes** button appears when a frame has an overlay. The overlay leaves the pixel comparison untouched.

The renderer reads `hit_response` for the fill. `HIT` defaults to red, `GRAB` is magenta, `HIT_GRAB` is pink, and `DETECT`, `DETECT_ALL` and `KILL_PROJECTILES` use orange. An ordinary hit with `projectile_interaction = "CAN_ONLY_HIT_PROJECTILES"` also uses orange. A `special_effect` of `TIPPER_STUN` or `AUTO_TIPPER_ONLY` changes only the outline to cyan. The name of a box has no effect on the color.

The output folder contains a portable HTML report, JSON with pixel counts and bounds, and contact sheets. The orange image shows the largest absolute channel change at each pixel. Bounds use an exclusive right and bottom edge. The CLI compares decoded RGBA, including color under transparent pixels. The browser file picker compares canvas pixels, which can discard hidden color. Use the CLI for repeatable measurements. The page holds the frames in memory, so split long high-resolution recordings by move.

With FFmpeg installed, `hitshop clip after/` writes a 60 Hz FFV1 MKV and checks every decoded byte against the ordered source frames. Supply consecutive frames.

## Check an effect

Run `hitshop particles effect.toml isolated/` to judge your own PNGs. One file named `background.png` can supply an empty control. The default is black. Pixels count when their largest composited channel difference exceeds `floor` (12 by default). The default minimum is eight pixels.

- `mode = "any"` accepts a blink on at least one requested frame.
- `mode = "all"` requires a visible effect on every listed frame.
- `mode = "onset"` requires darkness just before the first requested frame and light on that frame. Include all samples from the preceding frame through the last requested one.

Check the event with a move assertion separately. Look at the isolated layer together with the full image to judge size and attachment. The summary includes the peak pixel count and the next lit frame after the requested range. For performance measurements, `hitshop cost timings.json` takes a JSON object mapping each scope to at least three durations in milliseconds and reports medians and peaks.

## Record a decision

Run `hitshop review PATH/TO/report.json approve --note "contact reads clearly"`. The other choices are `reject` and `status`. A decision is local to the run and becomes stale when its evidence changes. It never changes the expected values. Copy an approved take into the reference folder yourself when the design changes. `hitshop case-changes HEAD` flags edited cases, removed files, tolerance changes and baseline edits for human review.
