from __future__ import annotations

import ipaddress
import json
import os
import subprocess
from pathlib import Path

import requests

NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def find_warp_cli() -> str | None:
    for p in (
        r"C:\Program Files\Cloudflare\Cloudflare WARP\warp-cli.exe",
        r"C:\Program Files (x86)\Cloudflare\Cloudflare WARP\warp-cli.exe",
    ):
        if os.path.exists(p):
            return p
    return None


def find_nordvpn() -> str | None:
    for p in (
        r"C:\Program Files\NordVPN\NordVPN.exe",
        r"C:\Program Files (x86)\NordVPN\NordVPN.exe",
    ):
        if os.path.exists(p):
            return p
    return None


def find_openvpn_gui() -> str | None:
    for p in (
        r"C:\Program Files\OpenVPN\bin\openvpn-gui.exe",
        r"C:\Program Files (x86)\OpenVPN\bin\openvpn-gui.exe",
    ):
        if os.path.exists(p):
            return p
    return None


# Group names accepted by `NordVPN.exe -c -g`. The Windows CLI cannot list them.
NORD_COUNTRIES = (
    "Albania", "Argentina", "Australia", "Austria", "Belgium",
    "Bosnia and Herzegovina", "Brazil", "Bulgaria", "Canada", "Chile",
    "Colombia", "Costa Rica", "Croatia", "Cyprus", "Czech Republic",
    "Denmark", "Estonia", "Finland", "France", "Georgia", "Germany",
    "Greece", "Hong Kong", "Hungary", "Iceland", "Indonesia", "Ireland",
    "Israel", "Italy", "Japan", "Latvia", "Lithuania", "Luxembourg",
    "Malaysia", "Mexico", "Moldova", "Netherlands", "New Zealand",
    "North Macedonia", "Norway", "Poland", "Portugal", "Romania",
    "Serbia", "Singapore", "Slovakia", "Slovenia", "South Africa",
    "South Korea", "Spain", "Sweden", "Switzerland", "Taiwan", "Thailand",
    "Turkey", "Ukraine", "United Arab Emirates", "United Kingdom",
    "United States", "Vietnam",
)


class VpnController:
    def __init__(self) -> None:
        self._ovpn_profiles: dict[str, Path] = {}

    def get_public_ip(self) -> str:
        sources = (
            ("https://api64.ipify.org?format=json", "json"),
            ("https://www.cloudflare.com/cdn-cgi/trace", "cloudflare"),
            ("https://checkip.amazonaws.com", "plain"),
            ("https://icanhazip.com", "plain"),
        )
        errors = []
        for url, response_format in sources:
            try:
                resp = requests.get(
                    url,
                    headers={"User-Agent": "PyroDock/0.1"},
                    timeout=5,
                )
                resp.raise_for_status()
                body = resp.text
                if response_format == "json":
                    data = json.loads(body)
                    address = data.get("ip") if isinstance(data, dict) else None
                elif response_format == "cloudflare":
                    address = None
                    for line in body.splitlines():
                        key, separator, value = line.partition("=")
                        if key == "ip" and separator:
                            address = value
                            break
                else:
                    address = body.strip()
                if not isinstance(address, str):
                    raise ValueError("response did not contain an IP address")
                return str(ipaddress.ip_address(address.strip()))
            except (requests.RequestException, ValueError) as exc:
                errors.append(f"{url}: {exc}")
        raise RuntimeError("All public IP sources failed: " + "; ".join(errors))

    def get_status(self) -> dict:
        ovpn_running = self._openvpn_running()
        return {
            "warp": self._warp_status(),
            "openvpn": "Connected" if ovpn_running else "Disconnected",
            "openvpn_profile": self._active_openvpn_profile() if ovpn_running else "",
            "nord": self._nord_status(),
            "installed": {
                "warp": find_warp_cli() is not None,
                "openvpn": find_openvpn_gui() is not None,
                "nord": find_nordvpn() is not None,
            },
        }

    def warp_connect(self) -> None:
        self.disconnect_all()
        self._run_warp("connect")

    def warp_disconnect(self) -> None:
        self._run_warp("disconnect")

    def nord_connect(self, country: str = "", server: str = "") -> None:
        self.disconnect_all()
        server = server.strip()
        country = country.strip()
        if server and server.casefold() not in {"any", "any server"}:
            self._run_nord("-c", "-n", server)
        elif country and country.casefold() != "recommended":
            self._run_nord("-c", "-g", country)
        else:
            self._run_nord("-c")

    def nord_countries(self) -> list[tuple[str, int]]:
        response = requests.get(
            "https://api.nordvpn.com/v1/servers/countries", timeout=15
        )
        response.raise_for_status()
        rows: list[tuple[str, int]] = []
        for item in response.json():
            name = item.get("name")
            if not isinstance(name, str) or not name.strip():
                continue
            if not item.get("serverCount"):
                continue
            rows.append((name.strip(), int(item["id"])))
        rows.sort(key=lambda row: row[0].casefold())
        return rows

    def nord_servers(self, country_id: int) -> list[str]:
        response = requests.get(
            "https://api.nordvpn.com/v1/servers",
            params={"filters[country_id]": country_id, "limit": 5000},
            timeout=20,
        )
        response.raise_for_status()
        names = [
            item["name"].strip()
            for item in response.json()
            if isinstance(item.get("name"), str) and item["name"].strip()
        ]
        names.sort(key=str.casefold)
        return names

    def nord_disconnect(self) -> None:
        self._run_nord("-d")

    @staticmethod
    def _run_warp(action: str) -> None:
        cli = find_warp_cli()
        if cli is None:
            raise RuntimeError("Cloudflare WARP CLI is not installed")
        result = subprocess.run(
            [cli, action],
            timeout=10,
            capture_output=True,
            text=True,
            creationflags=NO_WINDOW,
        )
        if result.returncode:
            detail = result.stderr.strip() or result.stdout.strip()
            raise RuntimeError(
                detail or f"warp-cli {action} failed with code {result.returncode}"
            )

    def _nord_status(self) -> str:
        if find_nordvpn() is None:
            return "not_installed"
        try:
            result = subprocess.run(
                ["netsh", "interface", "show", "interface", "name=NordLynx"],
                timeout=4,
                capture_output=True,
                text=True,
                creationflags=NO_WINDOW,
            )
        except Exception:
            return "error"
        text = f"{result.stdout}\n{result.stderr}".lower()
        if "connect state:" not in text:
            return "Disconnected"
        state = text.split("connect state:", 1)[1].splitlines()[0].strip()
        return "Connected" if state == "connected" else "Disconnected"

    def _run_nord(self, *args: str) -> None:
        cli = find_nordvpn()
        if cli is None:
            raise RuntimeError("NordVPN is not installed")
        result = subprocess.run(
            [cli, *args],
            timeout=20,
            capture_output=True,
            text=True,
            creationflags=NO_WINDOW,
        )
        if result.returncode:
            detail = result.stderr.strip() or result.stdout.strip()
            raise RuntimeError(
                detail or f"NordVPN {' '.join(args)} failed with code {result.returncode}"
            )


    @staticmethod
    def _parse_json_obj(val) -> dict | None:
        if isinstance(val, dict):
            return val
        if isinstance(val, str):
            try:
                parsed = json.loads(val)
                if isinstance(parsed, dict):
                    return parsed
            except Exception:
                pass
        return None

    def _read_connect_profiles(self) -> dict[str, Path]:
        appdata = os.environ.get("APPDATA", "")
        if not appdata:
            return {}
        base = Path(appdata) / "OpenVPN Connect"
        cfg_path = base / "config.json"
        profiles_dir = base / "profiles"
        if not cfg_path.is_file() or not profiles_dir.is_dir():
            return {}
        try:
            root = json.loads(cfg_path.read_text(encoding="utf-8"))
            persisted = self._parse_json_obj(root.get("persist:root"))
            if not persisted:
                return {}
            status_obj = self._parse_json_obj(persisted.get("status"))
            if not status_obj:
                return {}
            profiles_obj = self._parse_json_obj(status_obj.get("profiles"))
            if not profiles_obj:
                return {}
            result: dict[str, Path] = {}
            for uid, entry in profiles_obj.items():
                entry_obj = self._parse_json_obj(entry)
                if not entry_obj:
                    continue
                ovpn_path = profiles_dir / f"{uid}.ovpn"
                if not ovpn_path.is_file():
                    continue
                display = (
                    entry_obj.get("profileDisplayName")
                    or entry_obj.get("profileName")
                    or uid
                )
                if isinstance(display, str) and display.strip():
                    result[display.strip()] = ovpn_path
            return result
        except Exception:
            return {}

    def list_openvpn_profiles(self) -> list[str]:
        profiles_map = self._read_connect_profiles()

        candidates = [
            Path.home() / "OpenVPN" / "config",
            Path.home() / "Documents" / "OpenVPN" / "config",
            Path(r"C:\Program Files\OpenVPN\config"),
            Path(r"C:\Program Files\OpenVPN\config-auto"),
            Path(r"C:\Program Files (x86)\OpenVPN\config"),
        ]
        try:
            import winreg

            for root, subkey in (
                (winreg.HKEY_CURRENT_USER, r"Software\OpenVPN-GUI"),
                (winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\OpenVPN"),
            ):
                try:
                    with winreg.OpenKey(root, subkey) as key:
                        val, _ = winreg.QueryValueEx(key, "config_dir")
                        if val:
                            candidates.insert(0, Path(val))
                except OSError:
                    pass
        except ImportError:
            pass

        seen_stems = {p.stem for p in profiles_map.values()}
        for folder in candidates:
            if not str(folder) or not folder.is_dir():
                continue
            for p in sorted(folder.rglob("*.ovpn")):
                name = p.stem
                if name not in profiles_map and name not in seen_stems:
                    profiles_map[name] = p
                    seen_stems.add(name)

        self._ovpn_profiles = profiles_map
        return sorted(profiles_map.keys(), key=str.casefold)

    def openvpn_connect(self, profile: str) -> None:
        exe = find_openvpn_gui()
        if not exe:
            return
        self.disconnect_all()
        target = self._ovpn_profiles.get(profile)
        arg = target.name if target is not None else f"{profile}.ovpn"
        subprocess.Popen([exe, "--connect", arg])

    def openvpn_disconnect_all(self) -> None:
        gui = find_openvpn_gui()
        if gui is None:
            raise RuntimeError("OpenVPN GUI is not installed")
        subprocess.run(
            [gui, "--command", "disconnect_all"],
            timeout=3,
            creationflags=NO_WINDOW,
        )

    def disconnect_all(self) -> None:
        errors: list[str] = []
        for action in (self.warp_disconnect, self.nord_disconnect, self.openvpn_disconnect_all):
            try:
                action()
            except Exception as exc:
                errors.append(str(exc))
        if errors and len(errors) == 3:
            raise RuntimeError("; ".join(errors))

    def _warp_status(self) -> str:
        cli = find_warp_cli()
        if not cli:
            return "not_installed"
        try:
            r = subprocess.run(
                [cli, "--json", "status"],
                capture_output=True,
                text=True,
                timeout=4,
                creationflags=NO_WINDOW,
            )
            if r.returncode == 0 and r.stdout.strip():
                data = json.loads(r.stdout)
                s = data.get("status", "Unknown")
                if isinstance(s, dict):
                    return next(iter(s.keys()), "Unknown")
                if isinstance(s, str) and s:
                    return s
        except Exception:
            pass

        try:
            r = subprocess.run(
                [cli, "status"],
                capture_output=True,
                text=True,
                timeout=4,
                creationflags=NO_WINDOW,
            )
            out = (r.stdout or r.stderr or "").lower()
            if "connected" in out and "disconnected" not in out:
                return "Connected"
            if "connecting" in out:
                return "Connecting"
            if "disconnected" in out:
                return "Disconnected"
            return "Unknown" if r.returncode == 0 else "error"
        except Exception:
            return "error"

    def _openvpn_running(self) -> bool:
        try:
            r = subprocess.run(
                ["tasklist", "/FI", "IMAGENAME eq openvpn.exe", "/NH"],
                capture_output=True,
                text=True,
                timeout=2,
                creationflags=NO_WINDOW,
            )
            return "openvpn.exe" in r.stdout.lower()
        except Exception:
            return False

    @staticmethod
    def _log_is_connected(text: str) -> bool:
        lower = text.lower()
        connected_idx = lower.rfind("connected,success")
        init_idx = lower.rfind("initialization sequence completed")
        exiting_idx = lower.rfind("exiting")
        auth_failed_idx = lower.rfind("auth_failed")
        fatal_idx = lower.rfind("fatal error")
        return (
            connected_idx >= 0
            and connected_idx > exiting_idx
            and connected_idx > auth_failed_idx
            and connected_idx > fatal_idx
        ) or (
            init_idx >= 0
            and init_idx > exiting_idx
            and init_idx > auth_failed_idx
            and init_idx > fatal_idx
        )

    def _active_openvpn_profile(self) -> str:
        log_dir = Path.home() / "OpenVPN" / "log"
        if not log_dir.is_dir():
            return ""
        try:
            logs = sorted(
                log_dir.glob("*.log"),
                key=lambda p: p.stat().st_mtime,
                reverse=True,
            )
        except OSError:
            return ""
        if not logs:
            return ""

        chosen = None
        for log_file in logs:
            try:
                text = log_file.read_text(encoding="utf-8", errors="ignore")
            except OSError:
                continue
            if self._log_is_connected(text):
                chosen = log_file
                break

        if chosen is None:
            chosen = logs[0]

        config_name = chosen.stem
        for display_name, path in self._ovpn_profiles.items():
            if path.stem.casefold() == config_name.casefold():
                return display_name
        return config_name
