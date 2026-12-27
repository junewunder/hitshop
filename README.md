# Hitshop

Write a move test for a Rivals of Aether II Workshop character, play it in the Mod Kit and check what happened on each frame. Hitshop runs the same checks on saved recordings, so anyone can reproduce a failure without installing the game.

## Does Clairen’s tipper reach Armando?

Both fighters walk toward each other. Clairen presses attack with the stick halfway right on frame 30. Compare **frame 38**, the ninth frame of her forward tilt.

| [Walk 23 ticks](characters/clairen/cases/tipper_miss.toml) | [Same walk, hold shield](characters/clairen/cases/tipper_shield.toml) | [Walk 24 ticks](characters/clairen/cases/tipper_hit.toml) |
| --- | --- | --- |
| ![The tip stops just short of Armando’s hurtbox.](characters/clairen/references/tipper_miss/038.png) | ![The same tip touches Armando’s shield.](characters/clairen/references/tipper_shield/038.png) | ![After one extra tick of walking, the tip hits Armando.](characters/clairen/references/tipper_hit/038.png) |
| **Miss.** Armando stays idle. | **Block.** Shield health drops from 48.54 to 38.57. | **Hit.** Armando takes 9 damage and enters hitstun. |

The Mod Kit rendered all three views, including the grid, hitboxes and hurtboxes. The pictures are cropped to the fighters. The verdict comes from the server. Both a miss and a block deal zero damage, so the [shield test](characters/clairen/cases/tipper_shield.toml) also checks for `SHIELD_STUN`.

## Run the examples offline

With [Rust and Cargo](https://rustup.rs/) and Git installed, run the following commands. The first build downloads dependencies.

```sh
git clone https://github.com/junewunder/hitshop.git
cd hitshop
cargo run --locked -- test clairen
cargo run --locked -- strip clairen tipper_hit --frames 37,38,39
```

```text
PASS clairen ftilt
PASS clairen ftilt_play
PASS clairen tipper_hit
PASS clairen tipper_miss
PASS clairen tipper_shield
```

`ftilt` checks the authored attack and swipe. `ftilt_play` checks the [controller input](characters/clairen/cases/ftilt_play.toml) against a recording of the move from idle. The last three check the matches above.

![Armando is idle on frame 37 and in hitstun on frames 38 and 39.](docs/images/tipper-hit.png)

`strip` prints the paths to this PNG and an interactive inspector. Open it and step through [the hit recording](characters/clairen/traces/tipper_hit.json). On frame 38 Clairen has 9 ticks of hitpause remaining. Armando has 31.

Run `cargo run --locked -- test --jobs 2` for all 11 cases across Armando, Lua Clairen and 2D Hodan. On Linux and macOS, `cargo run --locked -- run-check cases` runs the same suite through [WFactory](docs/development.md#operator-checks).

## Play a change in the Kit

[Install the examples in a test copy](docs/examples.md#recapture-a-workshop-example) and open the Training Room with Play in Editor stopped. Run a single case with screenshots, or [configure a launcher](docs/runtime.md#launcher-contract) and play all seven input cases for Lua Clairen, Armando and 2D Hodan.

```sh
cargo run --locked -- capture characters/clairen/cases/tipper_hit.toml --frames 37,38,39 --hitboxes --hurtboxes
cargo run --locked -- sweep
```

`capture` drives the controllers and reads every server tick. The Kit runs the move and resolves collisions. Use either display flag alone, both or neither. The run folder contains the trace, verdict, original screenshots and `strip.png`. [See the setup and manual steps](docs/runtime.md#play-an-input-case).

Try changing the stick in [Clairen’s solo case](characters/clairen/cases/ftilt_play.toml) to `[0.0, 0.0]` and running `capture` on that file. The Kit starts a jab. Hitshop reports the first mismatch.

```text
frame 1 · attack expected "FTILT", observed "JAB"
```

## Inspect a move without the editor

![2D Hodan’s forward tilt on frames 17 through 20. Two active sprites cover different distances.](docs/images/hodan-ftilt.png)

[Hodan’s forward tilt](characters/hodan/cases/ftilt.toml) reaches 205 cm on frame 18 and 338.75 cm on frame 19. This strip uses recorded poses and a diagram of the scheduled attack volumes. Each numbered square is 100 cm.

```sh
cargo run --locked -- strip hodan ftilt --frames 17,18,19,20 --boxes --open
```

For a browser-only demo, [download Hitshop.html](https://github.com/junewunder/hitshop/raw/refs/heads/main/Hitshop.html) or open [the copy in this checkout](Hitshop.html). It compares Clairen’s forward tilt with a copy delayed by one frame. Step from frame 8 to 9 with **→** and turn on **Hitboxes**. Choose **Isolated effect** to check the swipe. **Open PNGs** compares your own numbered frames locally.

## Use your own project

Install the short command with `cargo install --locked --path .`. Run `hitshop new spring` in your fork and [add a case](docs/cases.md). Your Workshop project can stay where it is.

| Task | Guide |
| --- | --- |
| Repeat the Workshop inspections | [Example projects](docs/examples.md) |
| Compare two PNG folders or write a frame check | [Cases and evidence](docs/cases.md) |
| Export an FBX and check reimported joints | [Blender and the Mod Kit](docs/build.md) |
| Drive players, sample an attack or isolate an effect | [Recording a move](docs/runtime.md) |
| Run checks, jobs and MCP tools | [Development and WFactory](docs/development.md) |

Hitshop runs in Rust on Linux, macOS and Windows. Linux and macOS include the native [WFactory](https://github.com/junewunder/wfactory) commands. Ordinary use needs no separate `wf`, Python installation, model, account or API key. The optional Blender and Unreal bridges use the hosts’ embedded Python APIs.

Editor support is experimental. Testing used Blender 5.2.2 and a Linux Mod Kit setup with a custom launcher. Hitshop never publishes a mod. Inspect reports before sharing them because they can include your frames and traces.

Independent community project. Built with AI assistance. [MIT license](LICENSE) · [Font and example credits](docs/examples.md#credits)
