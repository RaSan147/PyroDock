# PowerDock (Rust/GPUI)

This is the GPUI port of the Python FloatingDock project. It lives in its own
crate next to the Python sources so both implementations can share the same
`config.json` while the port stabilizes.

## Run

From `src_rs`:

```powershell
cargo run --release
```

The first build downloads the pinned GPUI revision and the Rust 1.100
toolchain (see `rust-toolchain.toml`). Pass a config path as the first
argument to use a file other than `config.json` in the working directory.

## What is implemented

- Frameless, always-on-top dock window with Mica backdrop, dark glass root,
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
- Plugins: GPU (NVML), System (CPU/RAM/network with sparklines), Currency
  (Frankfurter rates, typed amount, popup currency selector, clipboard copy),
  OBS (obws WebSocket polling and controls), VPN (WARP/OpenVPN discovery and
  subprocess control, public IP), and Display (DDC/CI brightness/contrast plus
  `Ctrl+Alt+F9/F10` global scaling).
- Display enumeration uses the Windows monitor-config (WinAPI) DDC backend
  only when available, avoiding duplicate WinAPI+NVAPI entries on NVIDIA
  systems; there is no WMI/WMIC dependency.
- Inline SVG icons are embedded in `src/icons.rs`; the Python QPainter icon
  code is not ported.

## Intentional differences from the Python app

- v0 uses instant expand/collapse (no geometry animation).
- Currency selection uses a compact scrolling popup list; the amount is a
  focused text field rather than a Qt line edit. Missing selections do not
  render placeholder instructions.
- OBS connection settings (`obs.host`, `obs.port`, `obs.password`) are read
  from `config.json`; there is no modal password dialog yet.
- Display brightness/contrast use draggable sliders.
- VPN profile selection cycles through the discovered OpenVPN profiles.
- The display hotkeys use `RegisterHotKey` (one press per step), not the
  Python `pynput` key-down hold logic.

## Config shape

The Rust code reads and writes the same keys as the Python app, including
`window.geometry`, `window.expanded`, `window.pills.<plugin>`, `gpu.mode`,
`currency.from`, `currency.to`, `currency.amount`, and `obs.*`.
