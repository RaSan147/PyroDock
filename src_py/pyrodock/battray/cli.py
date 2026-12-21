from __future__ import annotations

import argparse
import json
import sys
import time

from .hid import HidDevice, WindowsHidTransport
from .model import DeviceBattery
from .poller import DevicePoller

VERSION = "2.15.4"


def _updated() -> str:
    return time.strftime("%H:%M:%S")


def _devices_json(devices: list[DeviceBattery]) -> str:
    updated = _updated()
    return json.dumps(
        {
            "version": VERSION,
            "updated": updated,
            "devices": [device.json_dict(updated=updated, version=VERSION) for device in devices],
        },
        ensure_ascii=False,
        indent=2,
    )


def _print_hid(devices: list[HidDevice]) -> None:
    print(
        json.dumps(
            {
                "version": VERSION,
                "updated": _updated(),
                "devices": [
                    {
                        "path": device.path,
                        "vid": f"{device.vid:04x}",
                        "pid": f"{device.pid:04x}",
                        "usage_page": f"{device.usage_page:04x}",
                        "usage": f"{device.usage:04x}",
                        "input_len": device.input_len,
                        "output_len": device.output_len,
                        "feature_len": device.feature_len,
                        "product": device.product,
                        "container_id": device.container_id,
                    }
                    for device in devices
                ],
            },
            ensure_ascii=False,
            indent=2,
        )
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="pyrodock-battray", description="BatTray-compatible device battery probe")
    parser.add_argument("--probe", action="store_true", help="probe connected devices")
    parser.add_argument("--json", action="store_true", help="emit probe JSON")
    parser.add_argument("--dump-hid", action="store_true", help="list HID interfaces")
    parser.add_argument("--diagnostics", action="store_true", help="print probe and HID diagnostics")
    parser.add_argument("--version", action="version", version=f"PyroDock Battray compat {VERSION}")
    args = parser.parse_args(argv)

    transport = WindowsHidTransport()
    if args.dump_hid:
        try:
            _print_hid(transport.enumerate())
        except (OSError, RuntimeError, ValueError, ImportError, AttributeError) as error:
            print(f"Unable to enumerate HID devices: {error}", file=sys.stderr)
            return 1
        return 0

    poller = DevicePoller()
    try:
        devices = poller.poll_all(transport, include_system_power=True)
    except (OSError, RuntimeError, ValueError, ImportError, AttributeError) as error:
        print(f"Unable to probe devices: {error}", file=sys.stderr)
        return 1

    if args.probe or args.json:
        if args.json:
            print(_devices_json(devices))
        else:
            print(f"PyroDock Battray probe — {len(devices)} device(s):")
            for device in devices:
                percent = "--" if device.percent is None else f"{device.percent}%"
                print(
                    f"  [{device.kind}] {device.name} ({device.connection.label()}) "
                    f"-> {percent} | {device.status} | id={device.id}"
                )
    elif args.diagnostics:
        print(_devices_json(devices))
    else:
        parser.print_help()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())