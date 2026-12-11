# Contributing to Evades Rust

Evades Rust is an unofficial native client and independent game-server implementation. We welcome contributions that improve ordinary gameplay, performance, correctness, portability and the local simulation. The project is still in development: do not assume an implemented interface implies complete compatibility with the official game.

Read [README.md](README.md) for installation and normal usage and [AGENTS.md](AGENTS.md) for repository-wide implementation constraints before making changes.

Independently implement the code, document external references and preserve their applicable license notices. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for third-party material. Do not publish private communications, credentials or proprietary source code.

## Choose work that survives the next engine

The current client and local server target the existing Evades protocol and gameplay model. The official game is moving to a new engine with a different network protocol. Once that engine is released, the project plans to rewrite the client and server for the new engine, including the network protocol and game mechanics.

There is no claim of compatibility with the new engine today. Its release schedule, protocol and exact mechanics should not be assumed. Reassess the new version from actual observations and available documentation when it arrives. Preserve reusable code where it still fits, but do not force the legacy protocol or simulation assumptions into the new architecture.

Until then, useful work includes fixing reproducible client bugs, improving rendering and input latency without changing gameplay, completing local simulation mechanics and maps, and making the code easier to test. Prefer small, isolated changes and independent components over building large new abstractions around the legacy protocol. Discuss major architectural changes with the maintainers before implementing them.

## Set up and find the right code

Follow the Windows prerequisites and build instructions in the [Quick start](README.md#quick-start). Python is needed for the data generators, not normal client or server runtime. Keep the original browser client and [Ravel](https://github.com/Pifary-dev/ravel) as separate references rather than copying their behavior into the project without validation.

| Location | Responsibility |
| --- | --- |
| [src/main.rs](src/main.rs), [src/app/](src/app/) | Client entry point, session lifecycle, menus, HUD and settings UI |
| [src/net/](src/net/) | Native HTTPS authentication, WebSocket transport and local connection |
| [src/game/](src/game/), [src/render/](src/render/) | Client input, prediction and presentation |
| [crates/evades-proto/](crates/evades-proto/) | Binary message codecs, frame and map encoding/decoding |
| [crates/evades-sim/](crates/evades-sim/) | Shared movement, projectile and enemy mechanics, progression, region lifecycle, observed world and scenario testing |
| [crates/evades-server/](crates/evades-server/) | Loopback server, real-time scheduling, sessions, chat and commands |
| [crates/evades-assets/](crates/evades-assets/), [crates/evades-platform/](crates/evades-platform/) | Embedded assets and definitions; native credential and browser support |

The authoritative simulation and the client's observed `World` have different roles. The simulation decides game outcomes; the observed world receives replicated server state. Render interpolation and client prediction must not overwrite authoritative observations. For shared mechanics, write small, pure state transitions in `evades-sim` and reuse them rather than maintaining different equations for the server and predictor.

Use [Scenario](crates/evades-sim/src/scenario.rs) and the `Game` interface for in-process simulation tests. They use seeded state, simulated ticks and per-player observations without opening sockets or sleeping. Reserve real-time scheduling and socket handling for `evades-server`. Use loopback WebSocket tests for protocol integration, not for every physics test.

Prefer compact, idiomatic Rust, stable entity identities, bounded allocations and queues, and data-oriented storage. Profile before making performance claims; report the build type, backend, scene, hardware and measurement method for benchmarks.

## Update protocol and game data

The existing Evades protocol is a custom fixed-width binary format, not Protocol Buffers. Update [data/schema.json](data/schema.json) when a verified schema change requires it, then regenerate the checked-in Rust codec instead of manually editing generated code:

```powershell
python tools/gen_schema.py data/schema.json crates/evades-proto/src/schema.rs
python tools/gen_schema.py data/schema.json crates/evades-proto/src/schema.rs --check
```

The shared [game configuration](data/config.json) contains hero and ability definitions. [data/render.json](data/render.json) holds visual and UI metadata. Check reference versions before changing these files; an older browser snapshot may not describe the current service.

The map catalog [data/regions.json](data/regions.json) combines authored maps from the local Evades playtest bridge export (2.4.0) with historical Ravel map definitions. Keep the extracted source trees separate from tracked code. Use `evades-playtest/extracted-luau/bridge/map` and a separate checkout at `ravel/`. The importer filters authored names against the legacy client region list and main ring. Preserve the [Ravel license notice](data/RAVEL-LICENSE.txt).

```powershell
python tools/import_playtest_maps.py
python tools/import_playtest_maps.py --check
```

The older Ravel-only importer remains available for historical data. Imported playtest rules are references to validate against legacy behavior, not proof of exact compatibility.

Ravel is a historical single-player reference, not the official authoritative simulation. Imported map definitions can contain unsupported zones, enemy behavior or assets. Do not silently substitute normal enemies or empty arenas to make a region pass validation. Distinguish verified, inferred and unimplemented rules.

## Reconstruct and verify game mechanics

Use the [capture-skill](.agents/skills/capture-skill/SKILL.md) when implementing or correcting an unknown ability, projectile or enemy behavior. It is a contributor workflow for empirical reconstruction and validation, not a gameplay feature permanently enabled in release builds.

The workflow is:

1. Inspect the schema, entity presence bits, packed updates, command lifecycle, coordinate units, server tick rate and relevant game definitions.
2. Add temporary, opt-in capture instrumentation and a separate prediction overlay in the F1 console when needed. Record finalized inputs only after transport acceptance and authoritative positions before render interpolation. Keep captures bounded and session-scoped.
3. Collect manual stationary and moving cases, including wall contacts, effects, levels, phase transitions and disappearance. Preserve raw observations and distinguish missing fields from explicit zero values.
4. Implement a pure one-tick model in the shared simulation. Validate it with independent recorded checkpoints and separate forecast error from replay error. Do not generate expected values using the same model under test.
5. Run focused tests, inspect the visual overlay where appropriate and report accuracy, unresolved cases and assumptions. Keep a reduced independent fixture for regression testing and remove temporary instrumentation when no longer needed.

The skill contains the detailed JSON Lines capture contract, sampling rules, visual verification procedure and cleanup requirements. Do not commit raw recordings containing account information, chat or session secrets. Compact repeated test data rather than storing large redundant coordinate arrays; retain meaningful edge cases and independent expected values.

## Validate changes

From the repository root, run the relevant focused tests during development and the complete checks before submitting a change:

```powershell
cargo test -p evades-sim
cargo test -p evades-server --test local_protocol
cargo test --lib --tests
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo build --release
```

For rendering changes, use an isolated directory and offline GPU smoke tests:

```powershell
.\target\release\evades-rust.exe --backend vulkan --data-dir "$env:TEMP\evades-rust-smoke" --smoke-frames 12
.\target\release\evades-rust.exe --backend opengl --data-dir "$env:TEMP\evades-rust-smoke" --render-fixture --smoke-frames 12
```

Smoke mode must not access real accounts, browser profiles, credentials or session caches. The render fixture is a bundled protocol scene, not a live game. Successful builds, offline tests and local server runs do not establish live-server compatibility or pixel-perfect visual parity. State which checks were actually run, and report failures or limitations rather than claiming unverified results.

For multiplayer changes, use isolated loopback clients and cover disconnects, concurrent players, per-view state, private chat routing and arena unloading where applicable. Credential tests must use synthetic values; preserve explicit browser-import consent, DPAPI storage, redacted errors and the separation between Local Network and official authentication. Do not connect automated tests to official services.

## Submit a contribution

Open an issue or start a discussion on the [project Discord](https://discord.gg/uEWczRwKFg) for substantial changes. For bug reports, include the build or revision, environment, reproduction steps, expected and actual behavior, and relevant sanitized logs. For a physics discrepancy, include the reference version, hero or enemy, map, initial conditions and the measured deviation.

Keep pull requests focused. Include a clear motivation, describe behavior changes, explain important design decisions and document the tests you ran. Update affected user-facing documentation in the existing workflow sections rather than adding a heading for every feature. Use commit messages in the form `type(scope): lowercase description`, such as `fix(sim): preserve player state across portals`.

Do not include credentials, local settings, runtime artifacts, unrelated changes or third-party checkouts in a contribution. Respect third-party licensing and ensure that you have the right to submit the material. Original code contributions are submitted under the project's [MIT License](LICENSE.md). Resolve questions about material under other terms with the maintainers before submitting it.
