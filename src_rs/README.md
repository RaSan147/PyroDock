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
  not enough room below, a resize grip, right-click menus, pill visibility
  toggles, and geometry/expanded-state persistence.
- Plugins: GPU (NVML), System (CPU/RAM/network with sparklines), Currency
  (Frankfurter rates, typed amount, clipboard copy), OBS (obws WebSocket
  polling and controls), VPN (WARP/OpenVPN discovery and subprocess control,
  public IP), and Display (DDC/CI brightness/contrast plus
  `Ctrl+Alt+F9/F10` global scaling).
- Inline SVG icons are embedded in `src/icons.rs`; the Python QPainter icon
  code is not ported.

## Intentional differences from the Python app

- v0 uses instant expand/collapse (no geometry animation).
- Currency currencies cycle with buttons instead of a dropdown; the amount is
  a focused text field rather than a Qt line edit.
- OBS connection settings (`obs.host`, `obs.port`, `obs.password`) are read
  from `config.json`; there is no modal password dialog yet.
- Display control uses `-`/`+` buttons instead of draggable sliders.
- VPN profile selection cycles through the discovered OpenVPN profiles.
- The display hotkeys use `RegisterHotKey` (one press per step), not the
  Python `pynput` key-down hold logic.

## Config shape

The Rust code reads and writes the same keys as the Python app, including
`window.geometry`, `window.expanded`, `window.pills.<plugin>`, `gpu.mode`,
`currency.from`, `currency.to`, `currency.amount`, and `obs.*`.
