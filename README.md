# Hitshop

Hitshop lets Rivals of Aether II Workshop creators step through a move, measure its reach and test the frames when hitboxes and effects appear.

![Lua Clairen’s forward tilt on frames 7, 8, 9 and 12. The blue tipper outline sweeps past the third grid line on frame 9.](docs/images/clairen-ftilt.png)

Clairen’s hitboxes come out on **frame 8**. The tipper reaches **307.92 cm** from the character origin on frame 9, just past the line marked 3. By frame 12 the hitboxes are gone but the swipe is still visible.

## Try the frame inspector

[Download Hitshop.html](https://github.com/junewunder/hitshop/raw/refs/heads/main/Hitshop.html) and open the saved file in a browser. It works offline. You can also open [the copy in this checkout](Hitshop.html).

The inspector compares the recorded move with a copy delayed by one frame. It opens at the first failed check, frame 8. Press **→** once and turn on **Hitboxes** to see the late attack. Choose **Isolated effect** to check the swipe on its own. **First change** jumps to frame 2, where the images first differ. **First failure** returns to frame 8.

To compare your own takes, choose **Open PNGs**. Select a set of numbered files for each take, with matching camera and image size. Hitshop pairs `before-008.png` with `jab8.png`. Use **←** and **→** to step and **Space** to play or pause. The files stay in the tab.

## Export a strip and run the tests

With [Rust and Cargo](https://rustup.rs/) and Git installed, run these commands in a terminal. The first build downloads the dependencies. The examples use saved measurements and work without the game, Blender or the Mod Kit.

```sh
git clone https://github.com/junewunder/hitshop.git
cd hitshop
cargo run --locked -- strip clairen ftilt --frames 7,8,9,12 --boxes
cargo run --locked -- test --jobs 2
```

`strip` prints paths to `strip.png` and an interactive `index.html` under `out/clairen/ftilt/`. Omit `--boxes` for the clean poses. `test` checks four cases across three projects and prints the path to a JSON report.

![2D Hodan’s forward tilt on frames 17 through 20. The two active frames use different sprites and cover different distances.](docs/images/hodan-ftilt.png)

2D Hodan’s [forward tilt](characters/hodan/cases/ftilt.toml) uses ten sprite frames over 31 game ticks. Reach jumps from 205 cm to 338.75 cm between frames 18 and 19. Step through the move with

```sh
cargo run --locked -- strip hodan ftilt --frames 17,18,19,20 --boxes --open
```

These strips show Mod Kit poses and the attack’s scheduled hitboxes. To check whether a move connected, record a playtest with a [runtime adapter](docs/runtime.md).

## Check a change

[Clairen’s case](characters/clairen/cases/ftilt.toml) checks the attack window, hitboxes and swipe together. Run the demo to generate the deliberately late take. Replace `RUN` below with the directory name printed by `demo`.

```sh
cargo run --locked -- demo
cargo run --locked -- test clairen --move ftilt --trace out/demo/RUN/trace.json
```

The test exits with a failure and tells you which frame to inspect.

```text
FAIL clairen ftilt
  frame 8 · window expected "Active", observed "Startup"
```

Run `cargo run --locked -- test clairen` to check the original again. Add `--json` for all mismatches and surrounding samples. The demo leaves the reference files alone.

## Use your own project

Run `cargo install --locked --path .` for the shorter `hitshop` command used in the guides. From a checkout, you can also use `cargo run --locked --` in its place.

Compare two directories with `hitshop compare before/ after/ --open`. To save repeatable checks, run `hitshop new spring` in your fork and [add a case and trace](docs/cases.md). Your Workshop project can stay where it is.

| To do this | Start here |
| --- | --- |
| Inspect Armando’s tail or Hodan’s grab | [Example projects and how to reproduce them](docs/examples.md) |
| Compare two PNG folders or write a move test | [Cases and frame evidence](docs/cases.md) |
| Export an FBX and check the reimported joints | [Blender and the Mod Kit](docs/build.md) |
| Sample an attack, check a particle or record gameplay | [Editor and runtime adapters](docs/runtime.md) |
| Build the standalone page or run native factory jobs | [Development and WFactory](docs/development.md) |

Hitshop runs in Rust on Linux, macOS and Windows. Linux and macOS also include [WFactory](https://github.com/junewunder/wfactory) checks, jobs and MCP tools. Ordinary use needs no separate `wf`, Python installation, model, account or API key. The optional Blender and Unreal bridges use the hosts’ embedded Python APIs.

Editor support is experimental. Testing used Blender 5.2.2 and a Linux Mod Kit setup with a custom launcher. Hitshop never publishes a mod. Inspect reports before sharing them because they can include your frames and traces.

Independent community project. Built with AI assistance. [MIT license](LICENSE) · [Font and example credits](docs/examples.md#credits)
