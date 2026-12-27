# Working on Hitshop

The inspector, Python CLI and WFactory harness use the same cases. Install Git and uv. Run from the checkout root.

```sh
uv run --locked python -m unittest discover -v
uv run --locked ruff check hitshop tools tests
uv run --locked hitshop test --jobs 2
uv run --locked hitshop budget
```

Edit `hitshop/viewer.html` for inspector changes. Each comparison embeds the viewer in its report.

## Optional WFactory setup

Hitshop was tested against [WFactory 66ddaba8](https://github.com/junewunder/wfactory/tree/66ddaba8dc41c54377121066a049b0dca4f4d0de). To build that version with Rust in an isolated location, run the following on Linux.

```sh
cargo install --locked --git https://github.com/junewunder/wfactory --rev 66ddaba8dc41c54377121066a049b0dca4f4d0de --root .local/wfactory plain-wf
.local/wfactory/bin/wf --version
```

Inspect [wf.toml](../wf.toml), the scripts it invokes and your fork's changes. If you agree, run `.local/wfactory/bin/wf trust` yourself in a terminal. Then try the examples and whole checks.

```sh
.local/wfactory/bin/wf try-tools --require-examples
.local/wfactory/bin/wf run-check workspace
.local/wfactory/bin/wf run-check cases
.local/wfactory/bin/wf run-check roster
.local/wfactory/bin/wf run-check regression
```

An MCP client can launch the same executable with `mcp` from the repository root. The small tools are `character_cases`, `frame_sample` and `explain_case`. Ask `run_check` for a complete check. Use `start_job` with a specific target for iteration.

| Job | Target |
| --- | --- |
| strip | `characters/spring/cases/jab.toml` |
| export | `characters/spring/character.toml` |
| isolate | `characters/spring/effects/spark.toml` |
| capture | A case with a configured runtime |
| drill | Whole roster, requires Blender |
| sweep | Whole roster, requires a runtime |

A target run doesn't establish full coverage. Inspect the verdict in the artifact, especially for visual jobs where producing the page is itself a success. WFactory tracks changed files. Use `--restart` with a check if inputs outside Git changed. The harness contains no unattended agent lanes. A connected agent can receive the information it requests, including traces.
