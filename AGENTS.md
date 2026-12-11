# Project context

This is an independent native Rust client for the online game **Evades**: https://evades.io.
The project supports the real game servers and an experimental standalone local server based on the shared headless Rust simulation. Official authentication uses native HTTPS and gameplay uses a direct TLS WebSocket. Local Network uses a separate loopback-only guest connection on port 5000; never transmit official credentials or cookies to it. Do not introduce Node.js, a bridge, or external helper processes for networking.
Rendering supports Vulkan and OpenGL without SDL. Honor the selected backend; never silently substitute Direct3D for Vulkan.

## Reference material

- https://evades.io is the source of the current web client and game assets. Use the original browser client as a reference for protocol, behavior, and visual parity, not as this application's source.
- Local browser snapshots and extracted data may lag behind the live site. Verify the reference version before regenerating data.
- The browser client does not contain the server simulation: movement, damage, and enemy behavior are resolved server-side. Client-side prediction is not authoritative server logic.
- Ravel (https://github.com/Pifary-dev/ravel) is an additional single-player reference for maps and movement, not the original Evades client or authoritative server simulation. Generate data/regions.json with tools/import_playtest_maps.py from the local playtest bridge export and Ravel maps.js; preserve source provenance and the Ravel license. Treat playtest behavior as a reference, not proof of current legacy parity. Label inferred mechanics and unsupported content.

## Project scope

- Maintain an independent native client and shared simulation/server with official-client compatibility.
- Pure physical models and independent simulation tests belong in evades-sim.
- Integrate changes across branches only when explicitly requested, never automatically.

## Constraints and conventions

- The game's binary protocol is a custom fixed-width format, **not protobuf**, despite the similar-looking schema. Change generated codecs through their generator, not by hand.
- Prefer compact, idiomatic Rust and data-oriented storage. Avoid unnecessary class hierarchies, wrappers, full entity clones, or unbounded queues and caches.
- Keep authoritative world state separate from prediction/planning and smoothed presentation. Record finalized inputs only after the transport accepts them.
- Browser cookies may only be extracted with explicit user consent; preserve the consent gate. Never commit cookies, tokens, saved credentials, or session caches.
- Encrypt stored credentials and sessions with Windows DPAPI; do not add a plaintext fallback. Never put authentication secrets in command-line arguments, environment variables, or logs.
- Offline tests, GPU smoke tests, and successful builds do not establish compatibility with live servers. State explicitly when live testing has not been performed.
- Use an isolated `EVADES_DATA_DIR` or `--data-dir` for smoke tests. Smoke mode must not access real accounts, sessions, browser profiles, or network authentication.
- Commit messages use `type(scope): lowercase description`, where type can be `feat`, `fix`, `config`, `build`, etc.
- Do not create Markdown (`.md`) files to document completed implementations unless the user explicitly requests them.

## Build and validation

- Build: `cargo build --release`.
- The default workspace builds both evades-rust and evades-server. Run server tests in-process or against ephemeral loopback listeners; do not connect tests to official services.
- Tests: `cargo test --lib --tests`.
- Formatting and lints: `cargo fmt --all -- --check` and `cargo clippy --all-targets -- -D warnings`.
- Generated codec check: `python tools/gen_schema.py data/schema.json crates/evades-proto/src/schema.rs --check`.
- Select graphics with `--backend vulkan` or `--backend opengl`, or Settings > Client (restart required).
- Offline UI smoke: `--smoke-frames 12`; add `--render-fixture` for the protocol/scene fixture. Neither is a live gameplay test.
