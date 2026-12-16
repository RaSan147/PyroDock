# PyroDock (Rust/GPUI)

This is the GPUI port of the Python PyroDock project. It lives in its own
crate next to the Python sources. The Python and Rust implementations use
separate config files so their saved settings do not conflict.

## Run

From `src_rs`:

```powershell
cargo run --release
```

The first build downloads the pinned GPUI revision and the Rust 1.100.1
toolchain (see `rust-toolchain.toml`). By default, Rust reads and saves
`config.rs.json` in the working directory. Pass a config path as the first
argument to use another file. The Windows startup script passes a config path
under `%APPDATA%\PyroDock`.

Windows release builds embed the icon in `../Assets/PyroDockLogo.ico`. The ICO
is checked in alongside its PNG source, so building does not require
ImageMagick. Regenerate it from the repository root when updating the logo:

```powershell
magick Assets\PyroDockLogo.png -define icon:auto-resize=256,128,64,48,32,16 Assets\PyroDockLogo.ico
```

## What is implemented

- Borderless, always-on-top popup dock window with an opaque rounded dark root
  (OS frame, shadow and acrylic accent disabled; transparent DirectComposition
  surface),
  drag grip, expand/collapse, blur-to-collapse, upward expansion when there is
  not enough room below, a footer resize grip, popup right-click menus, pill
  visibility toggles, and geometry/expanded-state persistence. While expanded,
  resizing uses the native Windows resize loop (edges/top or the footer grip);
  while collapsed, edge hit-testing is suppressed so it cannot be resized into
  an empty window.
- The first expanded height follows the dock content, capped to the display
  work area and scrolls when content is taller. Dragging the footer grip
  remembers a manual height (`window.manual_height`).
- A footer settings button opens the pill visibility menu as a popup; the
  header pill bar right-click opens the same menu.
- Perf charts (GPU, System) sample once per second and ease between samples with
  a one-sample delay while the dock is open.
- Plugins: GPU (all Windows adapters via DXGI/GPU counters, with NVML
  temperature support where available), System (CPU/RAM/network with sparklines), Currency
  (Frankfurter rates, typed amount, popup currency selector, clipboard copy),
  OBS (obws WebSocket polling, record/stream/pause, mic/desktop mute, open
  recordings folder), VPN (WARP/OpenVPN discovery and
  subprocess control, public IP), and Display (DDC/CI brightness/contrast plus
  `Ctrl+Alt+F9/F10` global scaling).
- Display enumeration uses the Windows monitor-config (WinAPI) DDC backend
  only when available, avoiding duplicate WinAPI+NVAPI entries on NVIDIA
  systems; there is no WMI/WMIC dependency.
- Inline SVG icons are embedded in `src/icons.rs`; the Python QPainter icon
  code is not ported.

## Intentional differences from the Python app

- Expand/collapse is geometry-animated (ease-out, ~140-240 ms) with the content
  kept mounted during the transition so tiles and charts are clipped smoothly
  instead of popping in or vanishing.
- Currency selection uses a compact scrolling popup list; the amount is a
  focused text field rather than a Qt line edit. Missing selections do not
  render placeholder instructions.
- The OBS tile has inline WebSocket URL and key fields; Connect/Enter saves
  `obs.url` (plus `obs.host`/`obs.port`) and `obs.password` and reconnects.
  For local OBS (`127.0.0.1`/`localhost`), if the saved key is stale the dock
  retries with the password from OBS's own `obs-websocket/config.json` and
  writes it back to the dock config.
  Only `ws://` URLs are supported (the `obws` dependency is built without TLS).
- Display brightness/contrast use draggable sliders.
- VPN profile selection cycles through the discovered OpenVPN profiles.
- The display hotkeys use `RegisterHotKey` (one press per step), not the
  Python `pynput` key-down hold logic.

## Config shape

The Rust code reads and writes the same keys as the Python app, including
`window.geometry`, `window.expanded`, `window.pills.<plugin>`, `gpu.mode`,
`currency.from`, `currency.to`, `currency.amount`, and `obs.*`.
