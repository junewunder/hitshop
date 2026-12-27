# Example projects

Run these commands from a checkout with `hitshop` installed, or replace `hitshop` with `cargo run --locked --`. The first three sections use only files in the repository.

## Check a match

```sh
hitshop test clairen --move tipper_hit
hitshop test armando hodan
hitshop strip clairen tipper_shield --frames 37,38,39
hitshop strip armando ftilt_play --frames 7,8,11
hitshop strip hodan grab_play --frames 8,9,13
```

The seven input cases contain 212 ticks of server observations and 22 selected Kit screenshots. Each recording has a companion `.meta.json` file with the case, trace and installed character digests. Changing the case or trace makes the recording stale.

| Input case | Check |
| --- | --- |
| [Clairen forward tilt](../characters/clairen/cases/ftilt_play.toml) | Half-right and attack select FTILT. The second window starts on frame 8. |
| [Armando forward tilt](../characters/armando/cases/ftilt_play.toml) | The tail enters recovery one tick earlier than Clairen’s sword. |
| [Hodan forward tilt](../characters/hodan/cases/ftilt_play.toml) | The second window lasts two ticks, starting on frame 18. |
| [Hodan grab](../characters/hodan/cases/grab_play.toml) | The grab misses and enters its recovery window on frame 13. |
| [Miss](../characters/clairen/cases/tipper_miss.toml), [shield](../characters/clairen/cases/tipper_shield.toml) and [hit](../characters/clairen/cases/tipper_hit.toml) | Vary the walk or hold shield. Check Armando’s state, damage and both players’ hitpause on frame 38. |

In the [hit trace](../characters/clairen/traces/tipper_hit.json), look for `"frame": 38`. Clairen has 9 ticks of hitpause remaining and Armando has 31. On the next tick both counters decrease while Clairen’s attack timer stays at 8. Compare the [block](../characters/clairen/traces/tipper_shield.json) and [miss](../characters/clairen/traces/tipper_miss.json) at the same tick.

## Inspect an attack

```sh
hitshop strip armando ftilt --frames 7,8,10,11 --boxes
hitshop strip hodan grab --frames 8,9,12,13 --boxes
```

![Armando’s tail reaches forward as three red outlines appear on frame 8 and disappear by frame 11.](images/armando-ftilt.png)

[Armando’s tail](../characters/armando/cases/ftilt.toml) reaches 224.47 cm on frame 8. Compare frames 10 and 11 to check the last active frame against the tail’s pose.

![2D Hodan’s grab on frames 8, 9, 12 and 13. The magenta grab volume stays in place while his hand is extended.](images/hodan-grab.png)

[Hodan’s standing grab](../characters/hodan/cases/grab.toml) holds the same sprite and grab volume from frames 9 through 12. Frame 13 follows the recovery route on a miss.

![Lua Clairen’s forward tilt before, during and after the active window.](images/clairen-ftilt.png)

Clairen’s tipper reaches 307.92 cm from the character origin on frame 9. By frame 12 the attack volumes are gone but the swipe is still visible. Export this strip and [Hodan’s forward tilt](../README.md#inspect-a-move-without-the-editor) with the following commands.

```sh
hitshop strip clairen ftilt --frames 7,8,9,12 --boxes
hitshop strip hodan ftilt --frames 17,18,19,20 --boxes
```

Each command prints the location of the selected PNG and an HTML inspector for **all** recorded frames. The layer switch on Clairen separates the swipe from the body. Turn on **Hitboxes** for each volume’s name, response, center and radius. The center is the endpoint on that tick. The outline can extend back to the previous center.

The pose diagrams use 100 cm squares and faint 20 cm divisions. Zero is the character origin. All four use the same 560 cm camera width. Hitshop adds a reference grid and optional schematic attack outlines to recorded poses. To see the actual Training Room grid, hitbox materials and character hurtboxes, [capture the match in the Kit](runtime.md#save-frames-from-the-match).

## Replay the saved evidence

```sh
hitshop list
hitshop budget
hitshop test --jobs 2
hitshop --json test clairen --move ftilt
hitshop validate clairen --saved characters/clairen/readbacks/attacks.json
hitshop validate armando --saved characters/armando/readbacks/attacks.json
hitshop validate hodan --saved characters/hodan/readbacks/attacks.json
```

- `budget` checks 12 declared article asset names across the three Workshop projects. The clip counts cover the sampled moves and layers.
- `test` checks the recorded samples against the current case. [Clairen’s trace](../characters/clairen/traces/ftilt.json) starts with pose 0 on case frame 1.
- `validate --saved` checks the selected attacks’ window lengths, routes and clip rates. Each snapshot contains only the attacks listed in that project’s manifest. A fresh `validate` reads the installed mod.

## Recapture a Workshop example

Use a separate Mod Kit project for experiments. The examples below link to the exact revisions used for the previews. With the editor closed, place each example’s `Scripts` and `UnrealAssets` directories directly under `Project/Content/ModContent/ID/` in that copy. Use an empty directory for each ID to avoid overwriting an existing project. The mod IDs are part of the Unreal asset paths.

| Source from Aether Studios | ID | Hitshop project |
| --- | --- | --- |
| [Lua Clairen](https://github.com/Rivals-2-Aether-Studios/Lua-Clairen/tree/51664d8b0add80820b6d7bd8a8a8afbb9b105d78) | `3520423817` | [Skeletal forward tilt and isolated swipe](../characters/clairen/character.toml) |
| [Armando](https://github.com/Rivals-2-Aether-Studios/Armando/tree/dac49a692d5fe174a9edd407a94af242a64bc543) | `3607712286` | [Skeletal forward tilt](../characters/armando/character.toml) |
| [2D Hodan](https://github.com/Rivals-2-Aether-Studios/2D-Hodan/tree/343262935130e74483023899935baef52ad97468) | `3752556104` | [Paper2D forward tilt and grab](../characters/hodan/character.toml) |

Set `kit` in [local settings](build.md). For a full installation check, run `hitshop validate clairen` with the editor closed.

For the [README comparison](../README.md#does-clairens-tipper-reach-armando), open the Training Room and leave Play in Editor stopped. Follow the [input case instructions](runtime.md#play-an-input-case) for each command. The README uses the same 768 × 480 crop of the 1532 × 1038 viewport at frame 38 in each run.

```sh
hitshop capture characters/clairen/cases/tipper_miss.toml --frames 37,38,39 --hitboxes --hurtboxes
hitshop capture characters/clairen/cases/tipper_shield.toml --frames 37,38,39 --hitboxes --hurtboxes
hitshop capture characters/clairen/cases/tipper_hit.toml --frames 37,38,39 --hitboxes --hurtboxes
```

For the pose strips and isolated swipe, open the Debug Room in the rendering editor, stay outside Play in Editor and run one command at a time.

```sh
hitshop pose characters/clairen/cases/ftilt.toml
hitshop pose characters/armando/cases/ftilt.toml
hitshop pose characters/hodan/cases/ftilt.toml
hitshop pose characters/hodan/cases/grab.toml
hitshop isolate characters/clairen/effects/swipe.toml
```

Without a [GUI launcher](runtime.md#launcher-contract), Hitshop prints a script path and a `finish` command. Use the editor’s **Execute Python Script** action on that script, wait for `isolate.json` in the run folder and run the printed command. Open the resulting `index.html` to compare the capture with the saved reference. Inspect any `error.txt` before retrying. The startup level can render too dark.

Animated materials can change between captures of the same pose. Check the recorded window, reach and effect visibility separately from the pixel difference. The first visible swipe sample is age 7, which is case frame 8. See [how the camera and timing work](runtime.md#preview-an-attack-outside-play).

## Credits

The Workshop previews use the three linked Aether Studios examples. The repository includes Hitshop project definitions, rendered inspection frames and measurements. Get the original scripts and editor assets from the linked projects. Character designs and game assets belong to their respective owners.

The PNG exporter uses [Roboto Medium](../src/images/font/Roboto-Medium.ttf) under the [Apache License 2.0](../src/images/font/LICENSE).
