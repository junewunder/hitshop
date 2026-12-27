# Hitshop

Hitshop helps Rivals of Aether II Workshop creators see what changed in a move and test whether it still behaves as intended.

## Test a move

Install [Rust and Cargo](https://rustup.rs/) and Git. From a terminal, run

```sh
git clone https://github.com/junewunder/hitshop.git
cd hitshop
cargo run --locked -- test --jobs 2
cargo run --locked -- demo --open
```

The four Workshop cases use saved recordings. The demo delays a copy of Lua Clairen’s forward tilt by one frame.

## Use it with your project

Run `cargo install --locked --path .` for the shorter `hitshop` command used in the guides. You can also replace `hitshop` with `cargo run --locked --` in any example from the checkout root.

- Compare two existing PNG folders with `hitshop compare before/ after/ --open`.
- For repeatable tests, fork the repository, clone your fork and run `hitshop new my-rig`. Keep as many characters as you want in your fork. Your Workshop project can stay where it is.
- Use `hitshop --help` to browse commands or `hitshop --json test my-rig` for all mismatches, hashes and surrounding samples.

| Goal | Guide |
| --- | --- |
| Write move tests, compare captures or check a particle | [Cases and frame evidence](docs/cases.md) |
| Share a rig, export FBX, check imports or inspect installed assets | [Blender and the Mod Kit](docs/build.md) |
| Record a live move, export TAS inputs or bring a runner | [Runtime adapters](docs/runtime.md) |
| Change the toolkit, run checks or connect an MCP client | [WFactory and development](docs/development.md) |

Hitshop is a Rust [WFactory](https://github.com/junewunder/wfactory) factory on Linux and macOS. Windows runs the same Workshop commands in Rust. No separate `wf` or Python installation, AI account, model or API key is needed. Blender and Unreal use their own embedded Python APIs for optional host operations.

**Early release.** The editor integrations are experimental. Local testing used Blender and a Linux Mod Kit installation with a custom launcher. TASMaster export is for manual playback. Unattended input needs a project-specific runner. Hitshop never publishes a mod. Reports can contain images and traces, so check what you share.

Built with AI assistance. [MIT license](LICENSE) · Independent community project.
