# Build and check a rig

Use your own rig and put Blender on your PATH or set its location below. The adapter has been tested with Blender 5.2.2.

With no IDs, `build` and `drill` select characters with a rig unless their manifests set `manual_build = true`. An explicit ID always attempts that project.

For local settings, create `.local/config.toml` at the repository root. Leave out any lines you don't need.

```toml
blender = 'C:\Tools\Blender\blender.exe'
kit = 'C:\R2ModKit'
```

## Share assets between characters

Save a copy of your rig as `.local/spring.blend` to keep the model out of Git. Create the `shared` directory and save this declaration as `shared/spring.toml`. Match the armature, action and bone names to your scene. The source path is relative to the repository root.

```toml
source = ".local/spring.blend"
armature = "Armature"
action = "Jab"
required = ["Pelvis", "Hand.R"]
cm = 0.1
degrees = 1.0
```

Run `hitshop new spring`. Replace its `characters/spring/character.toml` with the following.

```toml
id = "spring"
rig = "spring.toml"
shared = ["spring.toml"]
articles = []
clips = 1
```

Run `hitshop build spring`. Open `preview.png` in the printed run folder to check the mesh at the start, middle and end of the take. A second character can use the same rig declaration. Hitshop hashes the source automatically. List additional shared dependencies such as linked libraries and textures in `shared`.

Use a 60 Hz action, one root, and meshes bound to the named armature. For a subset of the scene, add `collection = "CollectionName"` to the rig TOML. This workflow exports one action per manifest. GLB import is experimental.

Hitshop checks vertex weights, required bones, the FBX skin binding and the reimported action length. It compares each bone's position and orientation on every sampled frame. `rig.json` identifies the worst bone and frame. `trace.json` contains each sample's maximum position error in centimeters and rotation error in degrees. You can replay that smaller file with `hitshop test CHARACTER --move MOVE --trace PATH/TO/trace.json`. The adapter disconnects joints on its temporary reimport because Blender can otherwise suppress translation on coincident joints. It leaves your source file alone.

## Dependencies and rebuilds

- `hitshop plan shared/spring.toml` lists the affected characters. Add `depends = ["armando"]` to a manifest to include an opponent's inputs. The plan follows those links through the roster. Unknown paths select the full roster.
- `hitshop build --jobs 2` runs offline exports in parallel. It checks source, tool and output hashes before reusing a result. Only successful builds replace the pointer in `out/CHARACTER/build/latest.json`.
- Linux and macOS can also restore an earlier export from WFactory's content cache. `hitshop cache list` shows the entries. They include the FBXs, rig measurements and preview. Run logs, local paths in requests and Kit readbacks stay in the run directory. Use `--force` for a fresh export. `--kit` always exports and imports again.
- `hitshop drill spring` compares the previous or incremental rig readback with a fresh one. The comparison covers sampled rig data. It does not assert byte-identical FBXs, textures or installed mods.
- `hitshop budget` checks declared article names across the roster. Use `articles = []` for a character with none. Missing declarations mean incomplete coverage. Set `article_limit` and `clip_warning` in an optional root `limits.toml`. These are your project's limits.

## Check a Mod Kit import

Close the editor before running `hitshop build spring --kit`. Hitshop uses the Kit's Unreal Python commandlet on Windows. For a custom setup, including Linux with Proton, set `editor_runner = ["/path/to/your/launcher"]` in local settings. See the [launcher contract](runtime.md). Linux testing used a separate local launcher. A working Proton prefix and Kit installation are outside this repository.

The adapter imports the FBXs with saving disabled into a new scratch namespace. It reads the skeleton, duration, frame count and joint positions from the Kit. Hitshop compares each bone's distance from its frame-one position with Blender's measurement. This catches a delayed extension. Equal travel in opposite directions can still pass this scalar check. The report keeps the coordinates for inspection. Sixteen samples at 60 Hz span fifteen intervals, or 0.25 seconds.

To recheck a completed import offline, run `hitshop kit-check out/spring/build/RUN` with the run ID from the build. It compares the saved `rig.json` and `kit.json` without opening either application.

## Validate an existing installation

Add a numeric Workshop `mod` ID at the top level of your character manifest. Run `hitshop validate spring` to inspect loaded attack and hurtbox assets for that mod. Hitshop reads animation rates, attack windows and collision shapes. For an explicit whiff route, include a table like this one with the names and counts from your design.

```toml
[attacks.ATT_Spring_Jab]
route = ["Start", "Strike", "End"]
frames = 16
last_frame = { grounded_animation = 15 }
```

Use an explicit route for branches. With no route the check sums all windows except strong-release holds. A saved `assets.json` can be rechecked with `hitshop validate spring --saved PATH/TO/assets.json`. That checks the supplied snapshot only. Hitshop has no offline asset writer, packaging step or Workshop uploader.
