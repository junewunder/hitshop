# Hitshop

Hitshop helps Rivals of Aether II Workshop creators see what changed in a move and test whether it still behaves as intended.

## Test a move

The command line can save reports, check recorded gameplay against expectations you write, and export a rig from Blender. Install [uv](https://docs.astral.sh/uv/getting-started/installation/) and run these commands in a terminal.

```sh
git clone https://github.com/junewunder/hitshop.git
cd hitshop
uv run --locked hitshop new spring
```

Add a [case and recorded trace](docs/cases.md) to your project, then run `uv run --locked hitshop test spring`.

## Use it with your project

You can keep your existing Workshop project where it is. Compare two PNG folders directly with `uv run hitshop compare before/ after/ --open`. For repeatable tests, fork this repository and run `uv run hitshop new my-rig` in your fork. Keep your character work there. You don't need to submit it upstream.

| Goal | Guide |
| --- | --- |
| Write move tests, compare captures or check a particle | [Cases and frame evidence](docs/cases.md) |
| Share a rig, export FBX, check imports or inspect installed assets | [Blender and the Mod Kit](docs/build.md) |
| Record a live move or bring your own test runner | [Runtime adapters](docs/runtime.md) |
| Run checks from an agent or contribute code | [WFactory and development](docs/development.md) |

**Early release.** The offline tools work on their own. The Blender and Mod Kit checks have been exercised on a local Linux installation with a custom editor launcher. Tests also covered live Play in Editor observation, isolated GPU Niagara captures and baked effect frames on that setup. These integrations are experimental. You can export TASMaster scripts for manual playback. Unattended input playback needs a project-specific runner. Hitshop never publishes a mod.

Hitshop was built with AI assistance. All features can be used without an AI account, model or API key. The optional agent interface uses [WFactory](https://github.com/junewunder/wfactory). The inspector has no server or telemetry. Reports can contain your images and traces, so check what you share.

[MIT license](LICENSE) · Independent community project.
