<p align="center">
  <a href="https://moonbot.pro/?utm_source=github&amp;utm_medium=social&amp;utm_campaign=organic&amp;utm_content=moonui_logo">
    <img src="assets/moonbot-logo-full.svg" alt="Moonbot" width="220">
  </a>
</p>

<h1 align="center">MoonUI</h1>

<p align="center">
  <b>Moonbot's standalone GPUI runtime and Moon component library for Rust desktop apps</b><br>
  Windows · macOS · Linux · Web
</p>

<p align="center">
  <a href="https://github.com/Moonbot-Tech/MoonUI/actions/workflows/moonui-guardrails.yml"><img src="https://github.com/Moonbot-Tech/MoonUI/actions/workflows/moonui-guardrails.yml/badge.svg" alt="Guardrails"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-4C6EF5" alt="License: Apache-2.0"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux%20%C2%B7%20Web-4C6EF5" alt="Platforms">
  <img src="https://img.shields.io/badge/built%20with-Rust-DEA584?logo=rust&logoColor=white" alt="Built with Rust">
  <img src="https://img.shields.io/badge/built%20on-GPUI-8B5CF6" alt="Built on GPUI">
  <img src="https://img.shields.io/badge/components-70%2B-16A34A" alt="70+ components">
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#repository-layout">Layout</a> ·
  <a href="#use-from-cargo">Usage</a> ·
  <a href="#build">Build</a> ·
  <a href="#documentation">Docs</a> ·
  <a href="#license">License</a>
</p>

MoonUI is a standalone GPUI runtime and component workspace: a self-contained extraction of [Zed](https://github.com/zed-industries/zed)'s GPUI, plus a Moon-themed port of Longbridge's [`gpui-component`](https://github.com/longbridge/gpui-component). It is the UI toolkit behind **[MoonTerminal](https://github.com/Moonbot-Tech/MoonTerminal)** and can be consumed by any Rust desktop app straight from Cargo — no external `gpui` dependency required.

<p align="center">
  <img src="crates/moon-ui-gallery/snapshots/baseline/Dark-Controls.png" alt="MoonUI component gallery — Controls" width="900">
</p>

## Features

- **Standalone GPUI runtime** — GPUI is extracted from Zed and vendored here (`moon-gpui`), so applications depend on this workspace directly instead of tracking upstream `gpui`.
- **Multi-platform backends** — a single `moon-gpui-platform` selector drives the Windows, macOS, Linux (X11 + Wayland), web, and headless backends.
- **70+ themed components** — buttons, inputs, tables, menus, overlays, accordions, tooltips, and more, ported from Longbridge `gpui-component` behind a Moon-facing API (`moon-ui`).
- **Moon theme & palette** — a light/dark design-token system (`MoonTheme` / `MoonPalette`); see [`PALETTE_SPEC.md`](docs/PALETTE_SPEC.md).
- **Embedded assets** — desktop builds embed icons in the binary with `RustEmbed`. Web builds fetch each icon over HTTP from `{endpoint}/assets/{path}` (`crates/moon-ui-components-assets`).
- **Component gallery** — a live gallery (`moon-ui-gallery`). The CI workflow `.github/workflows/moonui-guardrails.yml` runs `cargo test -p moon-ui-gallery` along with formatting and the xtask baseline checks. Pixel snapshots are compared locally with `tools/capture-gallery-snapshots.ps1 -Compare`.
- **Apache-2.0**, preserving upstream Zed and Longbridge licensing.

## Screenshots

From the component gallery (`cargo run -p moon-ui-gallery`), Moon dark theme:

<table>
  <tr>
    <td width="50%"><img src="crates/moon-ui-gallery/snapshots/baseline/Dark-Inputs.png" alt="Inputs" width="100%"></td>
    <td width="50%"><img src="crates/moon-ui-gallery/snapshots/baseline/Dark-Data.png" alt="Data" width="100%"></td>
  </tr>
  <tr>
    <td align="center"><sub>Inputs — text fields, text areas, select, sliders, color picker</sub></td>
    <td align="center"><sub>Data — virtual list, dock area, tab panel</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="crates/moon-ui-gallery/snapshots/baseline/Dark-Overlays.png" alt="Overlays" width="100%"></td>
    <td width="50%"><img src="crates/moon-ui-gallery/snapshots/baseline/Dark-Layout.png" alt="Layout" width="100%"></td>
  </tr>
  <tr>
    <td align="center"><sub>Overlays — dialogs, popovers, menus, notifications</sub></td>
    <td align="center"><sub>Layout — window frames, palette, status bar</sub></td>
  </tr>
</table>

## Repository Layout

| Crate | Role |
|---|---|
| [`moon-gpui`](crates/moon-gpui) | The GPUI facade applications depend on. |
| [`moon-gpui-platform`](crates/moon-gpui-platform) | Selects the Windows, macOS, Linux, web, and headless backends. |
| [`moon-gpui-windows`](crates/moon-gpui-windows) · [`-macos`](crates/moon-gpui-macos) · [`-linux`](crates/moon-gpui-linux) · [`-web`](crates/moon-gpui-web) | Per-platform GPUI backends. |
| [`moon-ui`](crates/moon-ui) | The public Moon UI facade for application code. |
| [`moon-ui-components`](crates/moon-ui-components) | The Moon-maintained component port (its Rust crate name stays `gpui_component` to keep port diffs readable). |
| [`moon-ui-components-assets`](crates/moon-ui-components-assets) | Desktop icons embedded with `RustEmbed`. Web icons are fetched from the asset endpoint. |
| [`moon-ui-gallery`](crates/moon-ui-gallery) | The component showcase. Pixel snapshots use `--features snapshot` and `tools/capture-gallery-snapshots.ps1`. |

The GPUI runtime is supported by a set of Zed-extracted crates (`moon-collections`, `moon-scheduler`, `moon-sum-tree`, `moon-refineable`, `moon-media`, `moon-http-client`, …) that applications never depend on directly.

## Use From Cargo

Applications depend on the public Git repository:

```toml
gpui = { package = "moon-gpui", git = "https://github.com/Moonbot-Tech/MoonUI", branch = "master" }
gpui_platform = { package = "moon-gpui-platform", git = "https://github.com/Moonbot-Tech/MoonUI", branch = "master", features = ["font-kit", "wayland", "x11"] }
moon-ui = { package = "moon-ui", git = "https://github.com/Moonbot-Tech/MoonUI", branch = "master" }
```

For local development, keep the public `Cargo.toml` unchanged and add a private path override in the consuming application's `.cargo/config.toml` (do not commit it):

```toml
[patch."https://github.com/Moonbot-Tech/MoonUI"]
moon-gpui = { path = "../MoonUI/crates/moon-gpui" }
moon-gpui-platform = { path = "../MoonUI/crates/moon-gpui-platform" }
moon-ui = { path = "../MoonUI/crates/moon-ui" }
```

Prefer `[patch]` over top-level `paths`: it replaces the same Git source without changing the shape of the dependency graph.

## Build

**Windows (MSVC):**

```powershell
cmd.exe /d /s /c 'call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul && cargo check -p moon-gpui --target x86_64-pc-windows-msvc'
cmd.exe /d /s /c 'call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul && cargo check -p moon-ui --target x86_64-pc-windows-msvc'
```

**macOS** requires Xcode; see the [`moon-gpui` README](crates/moon-gpui/README.md). The gallery turns on the `runtime_shaders` feature of `moon-gpui-platform`, which compiles the Metal shaders at run time. Without that feature, as in the dependency lines above, the build compiles them with `xcrun metal` and needs the Metal toolchain. **Linux** requires the GPUI Linux backend dependencies used by Zed.

Run the component gallery to browse everything MoonUI ships:

```bash
cargo run -p moon-ui-gallery
```

## Documentation

| Doc | What's inside |
|---|---|
| [Palette spec](docs/PALETTE_SPEC.md) | The Moon color/token system. |
| [Visual guardrails](docs/VISUAL_GUARDRAILS.md) | The local gallery screenshot compare (`tools/capture-gallery-snapshots.ps1`). |
| [Component audit](docs/COMPONENT_AUDIT.md) | Coverage and status of the ported components. |
| [Patch queue](docs/MOON_PATCH_QUEUE.md) | The maintainer workflow for re-syncing the GPUI extraction from upstream Zed. |

## License

MoonUI preserves upstream licensing from the projects it is built from.

- GPUI-derived crates are based on Zed and carry their original Zed license metadata. See the root [`LICENSE`](LICENSE) and crate-level `LICENSE-APACHE` files.
- Zed's GPL `zlog` / `ztracing` helper crates are intentionally not extracted. The remaining extracted GPUI crates are Apache-2.0.
- Moon UI component crates are an Apache-2.0 port of Longbridge `gpui-component`. The component crate keeps its upstream copyright notice in `crates/moon-ui-components/LICENSE-APACHE`.
- Moonbot-specific additions are distributed under Apache-2.0 unless a file or crate manifest says otherwise.

---

<p align="center">
  Moonbot · the GPUI runtime &amp; UI toolkit behind <a href="https://github.com/Moonbot-Tech/MoonTerminal">MoonTerminal</a> · <a href="https://moonbot.pro/?utm_source=github&amp;utm_medium=social&amp;utm_campaign=organic&amp;utm_content=moonui_footer">moonbot.pro</a>
</p>
