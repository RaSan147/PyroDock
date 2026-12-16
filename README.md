# PyroDock

PyroDock is a Windows desktop dock for monitoring and controlling system
services. It has a Python/PySide6 implementation in `src_py` and a Rust/GPUI port in
[`src_rs`](src_rs/README.md). 
- Linux, MacOS support, new plugins and feature/fix PR is welcome and requested.

## Features

- GPU, CPU, memory, and network monitoring
- Currency conversion
- OBS recording, streaming, and audio controls
- VPN profile discovery and control (OVPN GUI, OVPN Community, Cloudflare Warp)
- Display brightness and contrast controls
- A floating dock with configurable plugin visibility and window geometry

The Python implementation is the original app. The Rust implementation is an
active port; see its [README](src_rs/README.md) for implemented features and
differences.

<img width="905" height="85" alt="image" src="https://github.com/user-attachments/assets/9f9d8406-3dbf-4c25-9c30-71b2de82f2ef" />
<img width="623" height="621" alt="image" src="https://github.com/user-attachments/assets/6fc7d216-1d1e-4892-9d2b-78707f423b7a" />
<img width="618" height="269" alt="image" src="https://github.com/user-attachments/assets/c5e1e522-8374-44da-976b-b717c6d6aa9e" />


## Run the Python app

Python 3.10 or newer is required. From the repository root, create and activate
a virtual environment, install dependencies, and launch the app:

```powershell
py -m venv .venv
.\.venv\Scripts\Activate.ps1
python -m pip install -r src_py/requirements.txt
python src_py/main.py
```

To register the Python app to start at sign-in, run
`.\setup_startup_py.ps1` from PowerShell.

## Run the Rust app

Install Rust using the pinned toolchain in `src_rs/rust-toolchain.toml`, then
run the app from its crate directory:

```powershell
cd src_rs
cargo run --release
```

To register the Rust app to start at sign-in, build it first and run
`.\setup_startup_rs.ps1` from the repository root.

The Windows Rust executable embeds the app icon from
[`Assets/PyroDockLogo.png`](Assets/PyroDockLogo.png). To regenerate
the `.ico` after changing the PNG, run this from the repository root:

```powershell
magick Assets\PyroDockLogo.png -define icon:auto-resize=256,128,64,48,32,16 Assets\PyroDockLogo.ico
```

## Configuration

The implementations use separate configuration files by default in their
working directories:

- Python: `config.py.json` (startup root dir)
- Rust: `config.rs.json` (startup root dir)

Both apps read and write matching configuration keys. Each accepts a config
path as its first command-line argument; otherwise it uses the default path
shown above. The Windows startup scripts pass a profile path under
`%APPDATA%\PyroDock`.

The startup scripts register the app in the current user's Windows Startup
folder and store its config under the current user's roaming app-data folder.

## Tests

Run the Python unit tests from the repository root:

```powershell
python -m unittest discover -s src_py/tests -t src_py -v
```

Run the Rust tests from `src_rs`:

```powershell
cargo test --locked
```

GitHub Actions runs these test suites on pushes and pull requests. The Rust
workflow also builds a release executable with its embedded icon and uploads
it as a workflow artifact.

## License

PyroDock is licensed under the [MIT License](LICENSE).
