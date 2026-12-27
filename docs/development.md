# Working on Hitshop

Use a current stable Rust toolchain with Git, rustfmt and Clippy. Run from the checkout root. The short form `hitshop` in these guides means the installed binary or `cargo run --locked --`. For development use Cargo so an edit takes effect on the next command.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked -- list
cargo run --locked -- test --jobs 2
cargo run --locked -- test clairen --move tipper_hit
cargo run --locked -- budget
cargo run --locked -- validate clairen --saved characters/clairen/readbacks/attacks.json
cargo run --locked -- strip clairen ftilt --frames 7,8,9,12 --boxes
cargo run --locked -- demo
cargo run --locked -- standalone --check
```

The Rust tests use temporary projects and a small Rust process that answers the Blender, Kit and live-runner contracts. They can run without a game, Blender, Python, a model or an account. The roster commands after the suite check **your fork's** characters. To review edits to cases and evidence, run `hitshop case-changes HEAD`.

Edit [the viewer](../src/viewer.html) for inspector changes. Run `cargo run --locked -- standalone` to regenerate [Hitshop.html](../Hitshop.html) from the [delayed Clairen recording](../src/demo.rs). The standalone check compares the bytes. To refresh the examples, repeat the [editor captures](examples.md#recapture-a-workshop-example), review each report and copy the approved `images`, `trace.json` and any `isolated` frames to the move's `references`, `traces` and `layers` directories. Re-export the four [selected strips](examples.md#inspect-an-attack) to `docs/images/` and regenerate the standalone page. To check the controls by hand, step from frame 8 to 9, enable Hitboxes, jump to First change (2), then First failure (8). Try Overlay, Difference, Isolated effect and two matching PNG selections.

## How the factory works

[The factory](../src/factory.rs) links the public [wf crate at 66ddaba8](https://github.com/junewunder/wfactory/tree/66ddaba8dc41c54377121066a049b0dca4f4d0de). Both WFactory dependencies use that exact revision in [Cargo.toml](../Cargo.toml) and [Cargo.lock](../Cargo.lock). The [Workshop commands](../src/cli.rs) are registered on the factory. Its checks and jobs invoke this build of Hitshop or Cargo directly. It uses WFactory's process groups and content cache for exports. Only Blender and Unreal load the [host bridges](../bridges).

WFactory currently needs Unix process APIs. Linux and macOS have the full factory. On Windows the same Rust handlers run directly with local file locks and verified incremental build receipts. Factory checks, the shared WFactory cache and MCP require a Unix build. All platforms can use the HTML inspector.

### Operator checks

Run these commands from a Git checkout on Linux or macOS. On Linux, `run-check` starts jobs through the systemd user manager. If a container or SSH session has no user bus, use the [Cargo commands above](#working-on-hitshop) to run the checks directly.

```sh
hitshop describe
hitshop run-check workspace
hitshop run-check cases
hitshop run-check roster
hitshop run-check regression
hitshop run-check format
hitshop run-check lint
hitshop run-check inspector
```

`workspace` reads the manifests and lists cases. `cases` checks every recorded move, `roster` checks article declarations, and `regression` runs the Rust suite. The other three verify formatting, Clippy and the standalone page. WFactory tracks changed files. Use `--restart` with a check when inputs outside Git have changed. `hitshop help` lists the full factory interface. WFactory reserves `changes --after NUMBER` for its own release notes.

### MCP tools and jobs

To use the optional agent interface, point an MCP client at the installed `hitshop` executable with argument `mcp`, working directory set to your fork's root, using stdio. You can also set the executable to the absolute path of the built binary. No worker or automated lane is configured. A connected client can receive the information it requests, including traces.

| Read-only tool | Arguments |
| --- | --- |
| `character_cases` | `{}` |
| `frame_sample` | `{"character":"clairen","move":"tipper_hit","frame":38}` |
| `explain_case` | `{"report":"out/test/RUN/report.json"}` with a real run ID, or a live `result.json` |

Use `run_check` for a complete check. Use `start_job` with a name and, where required, a workspace-relative target. For example, `{"name":"strip","target":"characters/clairen/cases/ftilt.toml"}` produces a frame inspector. With the [Training Room and a GUI launcher](runtime.md#play-an-input-case) ready, `{"name":"capture","target":"characters/clairen/cases/tipper_hit.toml"}` plays one match and `{"name":"sweep"}` runs the set. Both use the same Mod Kit slot. Call `job` with the returned ID to wait for its output.

| Job | Target | Resource |
| --- | --- | --- |
| strip | `characters/clairen/cases/ftilt.toml` | Local images |
| pose | `characters/clairen/cases/ftilt.toml` | Rendering editor outside play |
| export | `characters/spring/character.toml` | Blender and [your rig](build.md) |
| isolate | `characters/clairen/effects/swipe.toml` | Mod Kit slot |
| capture | `characters/clairen/cases/tipper_hit.toml` | Mod Kit |
| drill | Default rigs, omit target | Blender |
| sweep | Playable cases, omit target. A custom runner receives the whole roster. | Mod Kit |

Check the verdict in each job’s report. A visual job can produce a page even when the move fails its checks. The [factory tests](../tests/factory.rs) exercise real JSON-RPC calls, refused targets, an operator check and a supervised job.

## Files and exit codes

Use `--json` before or after a Workshop command to print one JSON value. The exit code is 0 for success or a ready report, 1 for a failed or incomplete check or rejection, and 2 for blocked, stale, pending, untested or invalid requests. A batch has its own summary status. Inspect `results` for each character and move, including untested cases in an incomplete batch.

Keep machine settings and local launchers in `.local/`, generated evidence in `out/` and factory state in `.wf/`. All three are ignored. Files under `characters/` and `shared/` are visible to Git. Keep personal runs, installation paths, accounts and Mod Kit content out of public commits.
