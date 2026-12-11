![Evades Rust](assets/branding/banner.png)

# Evades Rust

Evades Rust is an **unofficial, independently developed native client** for [Evades](https://evades.io), with an experimental standalone game server and a reusable headless simulation.

The project aims to improve rendering performance, frame pacing and input responsiveness while preserving the gameplay of the official game. It also provides a foundation for community-developed game mechanics and local multiplayer without relying on a browser or the official servers.

Development is ongoing. Windows x86-64 is the validated platform. Account authentication and progress retrieval have been tested against the current official service, but live gameplay compatibility is not yet fully verified. The local server is playable with a limited set of maps, enemies and heroes; it is not a complete replacement for the official server.

This is an independent community project, not the official Evades client.

Join the [project Discord](https://discord.gg/uEWczRwKFg) to discuss development, share feedback and connect with other contributors.

## Quick start

Clone or download this repository and open a PowerShell terminal in its root. To build on Windows, install:

- Rust 1.95 or newer with the MSVC toolchain.
- Visual Studio Build Tools with MSVC and the Windows SDK.
- A graphics driver supporting Vulkan or OpenGL.

Build the workspace and launch the client:

```powershell
cargo build --release
.\target\release\evades-rust.exe
```

The build produces two executables in `target/release/`: `evades-rust.exe` (client) and `evades-server.exe` (local server). Game assets and application icons are embedded. No separate Node.js installation, SDL DLLs or networking bridge is required.

Choose **Evades Network** to connect to the official service, or start the local server in a second terminal:

```powershell
.\target\release\evades-server.exe
```

In the client, select **Local Network**, click **Play locally**, and choose a hero. The default server starts in Central Core and listens on `127.0.0.1:5000`. Local play requires no official account, cookies or internet connection once the software has been built.

## Usage

In **Evades Network**, sign in with your own account, play as a guest, or use a remembered account. The client supports server and region selection, account progress retrieval, hero selection, chat, a player roster, a minimap, customizable controls and optional client-side movement prediction. Prediction is disabled by default and does not replace authoritative server state.

On the hero selection screen, **Back** returns to sign-in without logging out. **Log out** removes the current session cache but retains remembered accounts.

Default controls:

| Action | Keys |
| --- | --- |
| Move | WASD or arrow keys |
| Focus | Shift |
| Abilities | 1, 2, 3 |
| Action | Space |
| Chat | Enter |
| Settings | Escape or O |
| Console | F1 |

Change bindings under **Settings > Controls**. Mouse movement and controller bindings are also supported. **Settings > Visual > Debug entity properties** displays server-provided entity properties; its **Players** option includes player entities. These diagnostic options are disabled by default.

For **Local Network**, multiple clients on the same computer can join the same simulation. The server currently binds only to loopback; hosting for other computers or public internet deployment is not supported. Local hero abilities are implemented for Magmax, Rime, Morfe and Shade. The simulation includes reference-derived enemy spawn types, projectiles, pellets, experience, upgrades, revival, respawn and area transitions. Empty arenas are unloaded and regenerated when visited again, while occupied arenas keep their state.

To inspect available starting regions or choose another one:

```powershell
.\target\release\evades-server.exe --list-regions
.\target\release\evades-server.exe --region "Central Core Hard"
```

The bundled catalog contains 68 map definitions (3,461 authored/static areas), including all 25 main-ring regions. Data is derived from the local Evades playtest bridge export (2.4.0) and historical [Ravel](https://github.com/Pifary-dev/ravel) maps. It targets the current legacy protocol, not the new playtest protocol. Exact official physics and complete play-throughs are not yet verified. Unsupported enemy types, special map assets, gated portals and procedural continuation (including Endless Echo) remain limitations. Run `evades-server.exe --list-regions` for current arena-loading coverage.

Local chat supports public messages, private messages, replies, blocking, spectating, session reset, surrender and region warps. Enter `/help` for the command list or `/rules` for the game guidelines. For example, `/warp ww` goes to Wacky Wonderland, `/warp random` selects an available destination, and `/reset Magmax` starts a new run. Block lists are session-local. Spectating leaves your original character in the simulation without active movement input; it can still be affected by the game.

## Configuration

Vulkan is the default graphics backend. To start with OpenGL instead:

```powershell
.\target\release\evades-rust.exe --backend opengl
```

Use **Settings > Client** to change the graphics API, VSync, FPS limit or display mode. Graphics API and VSync changes require a renderer restart. The default settings enable VSync and use no additional FPS cap. Windowed, borderless and exclusive fullscreen modes are available; native fullscreen switching has not yet been fully verified.

Preferences are stored in `%LOCALAPPDATA%\EvadesRust\settings.json`. Set `EVADES_DATA_DIR` or pass `--data-dir DIRECTORY` to use a different directory; the command-line option takes precedence. The client saves ordinary preferences separately from credentials. Run `--help` for available startup options.

Official authentication uses native HTTPS and gameplay uses a direct TLS WebSocket. Remembered credentials and session caches use Windows DPAPI encryption, with no plaintext fallback. Password-based accounts have separate session caches under `sessions/`; reconnecting reuses the selected scope. Guest, manual-cookie and browser-cookie login methods are also supported. The Local Network path is isolated from official authentication and does not send official credentials or cookies.

Browser-session import reads only the authorized local browser's Evades session and CSRF cookies, after explicit consent. Chromium app-bound encryption (`v20`) is not bypassed; use ordinary login, Firefox or manual cookie login when import is unavailable. Never share accounts, passwords or session tokens, or pass secrets through command-line arguments.

## Development

The client and server share the deterministic 60 Hz [evades-sim](crates/evades-sim) crate. Game mechanics run independently of rendering and network transport, allowing tests to advance simulated time without a running server. The [evades-proto](crates/evades-proto) crate implements the existing Evades binary protocol, including EMAP and packed position updates. The [evades-assets](crates/evades-assets) crate loads game definitions and visual resources, and [evades-platform](crates/evades-platform) handles platform-specific credential and browser integration.

Build and run the offline checks from the workspace root:

```powershell
cargo test --lib --tests
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
```

For contribution guidelines, source entry points, generated data, GPU smoke checks, the physics capture workflow and the planned transition to the next Evades engine, read [CONTRIBUTING.md](CONTRIBUTING.md). Repository-wide implementation conventions are in [AGENTS.md](AGENTS.md).

## License

The original project code is licensed under the [MIT License](LICENSE.md). See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for third-party resources, dependencies and applicable license notices.
