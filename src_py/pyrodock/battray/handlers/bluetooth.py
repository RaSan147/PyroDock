from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
from ctypes import POINTER, WINFUNCTYPE, byref, cast
from ctypes.wintypes import BOOL, DWORD, HANDLE, HWND, LPCWSTR, LPVOID, USHORT

from ..hid import GUID as _PyGUID
from ..hid import _guid_string
from ..model import (
    BatteryParts,
    ChargeStatus,
    ConnectionType,
    DeviceBattery,
    DeviceKind,
)
from . import rfcomm

_setupapi = ctypes.WinDLL("setupapi", use_last_error=True)
_kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
_bluetooth = ctypes.WinDLL("bluetoothapis", use_last_error=True)


def _api(dll, name, restype, argtypes):
    return WINFUNCTYPE(restype, *argtypes)((name, dll))


# SetupAPI
SetupDiGetClassDevsW = _api(
    _setupapi,
    "SetupDiGetClassDevsW",
    HANDLE,
    [ctypes.c_void_p, LPCWSTR, HWND, DWORD],
)
SetupDiEnumDeviceInfo = _api(
    _setupapi,
    "SetupDiEnumDeviceInfo",
    BOOL,
    [HANDLE, DWORD, ctypes.c_void_p],
)
SetupDiGetDeviceInstanceIdW = _api(
    _setupapi,
    "SetupDiGetDeviceInstanceIdW",
    BOOL,
    [HANDLE, ctypes.c_void_p, ctypes.c_wchar_p, DWORD, POINTER(DWORD)],
)
SetupDiGetDevicePropertyW = _api(
    _setupapi,
    "SetupDiGetDevicePropertyW",
    BOOL,
    [
        HANDLE,
        ctypes.c_void_p,
        ctypes.c_void_p,
        POINTER(DWORD),
        ctypes.c_void_p,
        DWORD,
        POINTER(DWORD),
        DWORD,
    ],
)
SetupDiEnumDeviceInterfaces = _api(
    _setupapi,
    "SetupDiEnumDeviceInterfaces",
    BOOL,
    [HANDLE, ctypes.c_void_p, ctypes.c_void_p, DWORD, ctypes.c_void_p],
)
SetupDiGetDeviceInterfaceDetailW = _api(
    _setupapi,
    "SetupDiGetDeviceInterfaceDetailW",
    BOOL,
    [HANDLE, ctypes.c_void_p, ctypes.c_void_p, DWORD, POINTER(DWORD), ctypes.c_void_p],
)
SetupDiDestroyDeviceInfoList = _api(
    _setupapi,
    "SetupDiDestroyDeviceInfoList",
    BOOL,
    [HANDLE],
)

# Kernel32
CreateFileW = _api(
    _kernel32,
    "CreateFileW",
    HANDLE,
    [LPCWSTR, DWORD, DWORD, LPVOID, DWORD, DWORD, HANDLE],
)
CloseHandle = _api(
    _kernel32,
    "CloseHandle",
    BOOL,
    [HANDLE],
)

# Bluetooth APIs
BluetoothGATTGetCharacteristics = _api(
    _bluetooth,
    "BluetoothGATTGetCharacteristics",
    ctypes.c_long,
    [HANDLE, ctypes.c_void_p, USHORT, ctypes.c_void_p, POINTER(USHORT), DWORD],
)
BluetoothGATTGetCharacteristicValue = _api(
    _bluetooth,
    "BluetoothGATTGetCharacteristicValue",
    ctypes.c_long,
    [HANDLE, ctypes.c_void_p, USHORT, ctypes.c_void_p, POINTER(USHORT), DWORD],
)

DIGCF_ALLCLASSES = 0x00000004
DIGCF_DEVICEINTERFACE = 0x00000010
DIGCF_PRESENT = 0x00000002
GENERIC_READ = 0x80000000
FILE_SHARE_READ = 0x00000001
FILE_SHARE_WRITE = 0x00000002
OPEN_EXISTING = 3
INVALID_HANDLE_VALUE = ctypes.c_void_p(-1).value
S_OK = 0
BLUETOOTH_GATT_FLAG_NONE = 0
GATT_BATTERY_LEVEL_UUID = 0x2A19

GUID_BLE_BATTERY_SERVICE = _PyGUID(
    0x0000180F,
    0x0000,
    0x1000,
    (0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB),
)


class DEVPROPKEY(ctypes.Structure):
    _fields_ = [("fmtid", _PyGUID), ("pid", wt.DWORD)]


class SP_DEVICE_INTERFACE_DATA(ctypes.Structure):
    _fields_ = [
        ("cbSize", wt.DWORD),
        ("InterfaceClassGuid", _PyGUID),
        ("Flags", wt.DWORD),
        ("Reserved", wt.DWORD),
    ]


class SP_DEVICE_INTERFACE_DETAIL_DATA_W(ctypes.Structure):
    _fields_ = [("cbSize", wt.DWORD), ("DevicePath", wt.WCHAR * 1)]


class SP_DEVINFO_DATA(ctypes.Structure):
    _fields_ = [
        ("cbSize", wt.DWORD),
        ("ClassGuid", _PyGUID),
        ("DevInst", wt.DWORD),
        ("Reserved", ctypes.c_void_p),
    ]


class BTH_LE_UUID(ctypes.Structure):
    _fields_ = [
        ("ShortUuid", wt.USHORT),
        ("_reserved", ctypes.c_ubyte * 14),
        ("IsShortUuid", wt.USHORT),
    ]


class BTH_LE_GATT_CHARACTERISTIC(ctypes.Structure):
    _fields_ = [
        ("CharacteristicUuid", BTH_LE_UUID),
        ("ServiceHandle", wt.USHORT),
        ("AttributeHandle", wt.USHORT),
        ("IsReadable", ctypes.c_ubyte),
        ("IsWritable", ctypes.c_ubyte),
        ("IsWriteNoResponse", ctypes.c_ubyte),
        ("IsIndicatable", ctypes.c_ubyte),
        ("IsBroadcastable", ctypes.c_ubyte),
        ("IsNotifiable", ctypes.c_ubyte),
    ]


class BTH_LE_GATT_CHARACTERISTIC_VALUE(ctypes.Structure):
    _fields_ = [
        ("DataSize", wt.USHORT),
        ("DataOffset", wt.USHORT),
        ("Data", ctypes.c_ubyte * 1),
    ]


DEVPKEY_BLUETOOTH_BATTERY = DEVPROPKEY(
    _PyGUID(
        0x104EA319, 0x6EE2, 0x4701, (0xBD, 0x47, 0x8D, 0xDB, 0xF4, 0x25, 0xBB, 0xE5)
    ),
    2,
)
DEVPKEY_DEVICE_IS_CONNECTED = DEVPROPKEY(
    _PyGUID(
        0x83DA6326, 0x97A6, 0x4088, (0x94, 0x53, 0xA1, 0x92, 0x3F, 0x57, 0x3B, 0x29)
    ),
    15,
)
DEVPKEY_BLUETOOTH_CLASS_OF_DEVICE = DEVPROPKEY(
    _PyGUID(
        0x2BD67D8B, 0x8BEB, 0x48D5, (0x87, 0xE0, 0x6C, 0xDA, 0x34, 0x28, 0x04, 0x0A)
    ),
    10,
)
DEVPKEY_Device_Class = DEVPROPKEY(
    _PyGUID(
        0xA45C254E, 0xDF1C, 0x4EFD, (0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0)
    ),
    8,
)
DEVPKEY_Device_ContainerId = DEVPROPKEY(
    _PyGUID(
        0x8C7ED206, 0x3F8A, 0x4827, (0xB3, 0xAB, 0xAE, 0x9E, 0x1F, 0xAE, 0xFC, 0x6C)
    ),
    2,
)
DEVPKEY_Device_FriendlyName = DEVPROPKEY(
    _PyGUID(
        0xA45C254E, 0xDF1C, 0x4EFD, (0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0)
    ),
    14,
)
DEVPKEY_Device_DeviceDesc = DEVPROPKEY(
    _PyGUID(
        0xA45C254E, 0xDF1C, 0x4EFD, (0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0)
    ),
    2,
)


def _guid_from_uuid_string(uuid_str: str) -> _PyGUID:
    digits = uuid_str.replace("{", "").replace("}", "").replace("-", "")
    data1 = int(digits[0:8], 16)
    data2 = int(digits[8:12], 16)
    data3 = int(digits[12:16], 16)
    data4 = bytes.fromhex(digits[16:32])
    return _PyGUID(data1, data2, data3, (*data4,))


def read_prop_string(dev_info, dev_data, key) -> str | None:
    prop_type = wt.DWORD(0)
    buf = ctypes.create_unicode_buffer(256)
    needed = wt.DWORD(0)
    ok = SetupDiGetDevicePropertyW(
        dev_info,
        byref(dev_data),
        byref(key),
        byref(prop_type),
        ctypes.cast(buf, ctypes.c_void_p),
        512,
        byref(needed),
        0,
    )
    if not ok:
        return None
    value = buf.value.strip()
    return value or None


def read_prop_u8(dev_info, dev_data, key) -> int | None:
    prop_type = wt.DWORD(0)
    value = wt.BYTE(0)
    needed = wt.DWORD(0)
    ok = SetupDiGetDevicePropertyW(
        dev_info,
        byref(dev_data),
        byref(key),
        byref(prop_type),
        ctypes.cast(byref(value), ctypes.c_void_p),
        1,
        byref(needed),
        0,
    )
    if not ok:
        return None
    return value.value


def read_prop_u32(dev_info, dev_data, key) -> int | None:
    prop_type = wt.DWORD(0)
    value = wt.DWORD(0)
    needed = wt.DWORD(0)
    ok = SetupDiGetDevicePropertyW(
        dev_info,
        byref(dev_data),
        byref(key),
        byref(prop_type),
        ctypes.cast(byref(value), ctypes.c_void_p),
        4,
        byref(needed),
        0,
    )
    if not ok:
        return None
    return value.value


def read_prop_guid(dev_info, dev_data, key) -> str | None:
    prop_type = wt.DWORD(0)
    guid = _PyGUID()
    needed = wt.DWORD(0)
    ok = SetupDiGetDevicePropertyW(
        dev_info,
        byref(dev_data),
        byref(key),
        byref(prop_type),
        ctypes.cast(byref(guid), ctypes.c_void_p),
        ctypes.sizeof(_PyGUID),
        byref(needed),
        0,
    )
    if not ok:
        return None
    return _guid_string(guid)


def _instance_id(dev_info, dev_data) -> str | None:
    id_buf = ctypes.create_unicode_buffer(512)
    required = wt.DWORD(0)
    if not SetupDiGetDeviceInstanceIdW(
        dev_info, byref(dev_data), id_buf, 512, byref(required)
    ):
        return None
    return id_buf.value


def query_ble_gatt_batteries(blocked) -> dict[str, int]:
    map_: dict[str, int] = {}
    dev_info = SetupDiGetClassDevsW(
        byref(GUID_BLE_BATTERY_SERVICE),
        None,
        None,
        DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
    )
    if dev_info == INVALID_HANDLE_VALUE:
        return map_
    try:
        index = 0
        while True:
            iface = SP_DEVICE_INTERFACE_DATA()
            iface.cbSize = ctypes.sizeof(SP_DEVICE_INTERFACE_DATA)
            if not SetupDiEnumDeviceInterfaces(
                dev_info, None, byref(GUID_BLE_BATTERY_SERVICE), index, byref(iface)
            ):
                break
            index += 1
            required = wt.DWORD(0)
            SetupDiGetDeviceInterfaceDetailW(
                dev_info, byref(iface), None, 0, byref(required), None
            )
            if required.value < ctypes.sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W):
                continue
            raw = (ctypes.c_ubyte * ((required.value + 3) // 4 * 4))()
            detail = cast(raw, POINTER(SP_DEVICE_INTERFACE_DETAIL_DATA_W))
            detail.contents.cbSize = ctypes.sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W)
            dev_node = SP_DEVINFO_DATA()
            dev_node.cbSize = ctypes.sizeof(SP_DEVINFO_DATA)
            if not SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                byref(iface),
                detail,
                required,
                byref(required),
                byref(dev_node),
            ):
                continue
            cid = read_prop_guid(dev_info, dev_node, DEVPKEY_Device_ContainerId)
            if cid is None or rfcomm.paused_hid_compat(blocked, cid):
                continue
            path_ptr = ctypes.cast(ctypes.addressof(raw) + 4, POINTER(wt.WCHAR))
            handle = CreateFileW(
                path_ptr,
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                0,
                None,
            )
            if handle == INVALID_HANDLE_VALUE:
                continue
            try:
                char_count = wt.USHORT(0)
                BluetoothGATTGetCharacteristics(
                    handle, None, 0, None, byref(char_count), BLUETOOTH_GATT_FLAG_NONE
                )
                if char_count.value <= 0:
                    continue
                chars = (BTH_LE_GATT_CHARACTERISTIC * char_count.value)()
                actual = wt.USHORT(0)
                hr = BluetoothGATTGetCharacteristics(
                    handle,
                    None,
                    char_count.value,
                    chars,
                    byref(actual),
                    BLUETOOTH_GATT_FLAG_NONE,
                )
                if hr != S_OK:
                    continue
                for ch in chars[: min(actual.value, char_count.value)]:
                    uuid = ch.CharacteristicUuid
                    if (
                        not uuid.IsShortUuid
                        or uuid.ShortUuid != GATT_BATTERY_LEVEL_UUID
                    ):
                        continue
                    if not ch.IsReadable:
                        continue
                    val_size = wt.USHORT(0)
                    BluetoothGATTGetCharacteristicValue(
                        handle, ch, 0, None, byref(val_size), BLUETOOTH_GATT_FLAG_NONE
                    )
                    if val_size.value < ctypes.sizeof(BTH_LE_GATT_CHARACTERISTIC_VALUE):
                        continue
                    vbuf = (ctypes.c_ubyte * val_size.value)()
                    vptr = cast(vbuf, POINTER(BTH_LE_GATT_CHARACTERISTIC_VALUE))
                    out_size = wt.USHORT(0)
                    hr2 = BluetoothGATTGetCharacteristicValue(
                        handle,
                        ch,
                        val_size.value,
                        vptr,
                        byref(out_size),
                        BLUETOOTH_GATT_FLAG_NONE,
                    )
                    if hr2 != S_OK:
                        continue
                    if vptr.contents.DataSize >= 1:
                        pct = vptr.contents.Data[0]
                        if pct <= 100:
                            map_[cid] = pct
                            break
            finally:
                CloseHandle(handle)
    finally:
        SetupDiDestroyDeviceInfoList(dev_info)
    return map_


def classify_bt_device(name: str, cod: int | None, has_audio_node: bool) -> DeviceKind:
    if cod is not None:
        major = (cod >> 8) & 0x1F
        minor = (cod >> 2) & 0x3F
        if major == 0x02:
            return DeviceKind.Phone
        if major == 0x04:
            return DeviceKind.Speaker if minor == 0x05 else DeviceKind.Headset
        if major == 0x05:
            low = minor & 0x0F
            high = (minor >> 4) & 0x03
            if low in (0x01, 0x02):
                return DeviceKind.Gamepad
            if high == 0x02:
                return DeviceKind.Mouse
            if high == 0x01:
                return DeviceKind.Keyboard
    lowered = name.lower()
    mouse_words = (
        "mouse",
        "mx master",
        "mx anywhere",
        "viper",
        "deathadder",
        "g pro",
        "superlight",
        "basilisk",
        "aerox",
        "harpe",
        "gladius",
        "keris",
        "lamzu",
        "pulsar",
        "mchose",
        "scyrox",
        "zaopin",
        "ajazz",
    )
    if any(word in lowered for word in mouse_words):
        return DeviceKind.Mouse
    headset_words = (
        "airpods",
        "buds",
        "beats",
        "headphone",
        "headset",
        "wh-",
        "wf-",
        "linkbuds",
        "inzone",
        "nothing ear",
        "ear (",
        "quietcomfort",
        "jbl tune",
        "jbl live",
        "jbl tour",
        "jbl quantum",
        "jbl wave",
        "jbl vibe",
        "jbl endurance",
        "jbl reflect",
        "momentum",
        "xm3",
        "xm4",
        "xm5",
        "barracuda",
        "blackshark",
        "virtuoso",
        "hs80",
        "arctis",
        "qc",
        "freebuds",
        "earbud",
        "kulak",
    )
    if any(word in lowered for word in headset_words):
        return DeviceKind.Headset
    if any(
        word in lowered
        for word in (
            "controller",
            "dualsense",
            "dualshock",
            "xbox",
            "gamepad",
            "pro controller",
        )
    ):
        return DeviceKind.Gamepad
    if any(
        word in lowered
        for word in (
            "keyboard",
            "keychron",
            "mx keys",
            "nuphy",
            "aula",
            "akko",
            "monsgeek",
            "wooting",
            "epomaker",
            "royal kludge",
            "anne pro",
            "hhkb",
            "klavye",
        )
    ):
        return DeviceKind.Keyboard
    if any(
        word in lowered
        for word in (
            "speaker",
            "jbl go",
            "jbl clip",
            "jbl xtreme",
            "jbl pulse",
            "jbl",
            "flip",
            "charge",
            "boombox",
            "partybox",
            "soundlink",
            "marshall",
            "megaboom",
            "wonderboom",
            "soundcore motion",
        )
    ):
        return DeviceKind.Speaker
    if any(word in lowered for word in ("iphone", "galaxy s", "pixel", "phone")):
        return DeviceKind.Phone
    if has_audio_node:
        return DeviceKind.Headset
    return DeviceKind.Bluetooth


def is_noise_name(name: str) -> bool:
    lowered = name.lower()
    return any(
        token in lowered
        for token in (
            "avrcp",
            "hands-free",
            "service discovery",
            "device identification",
            "personal area network",
            "phonebook",
            "microsoft bluetooth",
            "rfcomm",
            "generic attribute",
            "generic access",
            "battery service",
            "device information service",
            "a2dp",
            "bluetooth hid device",
            "hid-compliant",
        )
    )


class _BtGroup:
    __slots__ = (
        "battery",
        "classic_addr",
        "cod",
        "connected",
        "container_id",
        "explicitly_disconnected",
        "fallback_name",
        "has_audio_node",
        "is_system_adapter",
        "primary_name",
    )

    def __init__(self, container_id: str) -> None:
        self.classic_addr: int | None = None
        self.container_id = container_id
        self.primary_name: str | None = None
        self.fallback_name: str | None = None
        self.connected = False
        self.explicitly_disconnected = False
        self.battery: int | None = None
        self.cod: int | None = None
        self.has_audio_node = False
        self.is_system_adapter = False


def _classic_address(instance: str) -> int | None:
    token = (
        instance.removeprefix("BTHENUM\\DEV_").split("\\")[0]
        if instance.upper().startswith("BTHENUM\\DEV_")
        else None
    )
    if (
        token is None
        or len(token) != 12
        or not all(
            ch.isascii() and ch.isdigit() or ch.lower() in "abcdef" for ch in token
        )
    ):
        return None
    try:
        address = int(token, 16)
    except ValueError:
        return None
    return address if address != 0 else None


def poll_bluetooth(blocked) -> list[DeviceBattery]:
    gatt_batteries = query_ble_gatt_batteries(blocked)
    groups: dict[str, _BtGroup] = {}
    dev_info = SetupDiGetClassDevsW(None, None, None, DIGCF_PRESENT | DIGCF_ALLCLASSES)
    if dev_info == INVALID_HANDLE_VALUE:
        return []
    try:
        index = 0
        while True:
            dev_data = SP_DEVINFO_DATA()
            dev_data.cbSize = ctypes.sizeof(SP_DEVINFO_DATA)
            if not SetupDiEnumDeviceInfo(dev_info, index, byref(dev_data)):
                break
            index += 1
            instance = _instance_id(dev_info, dev_data)
            if instance is None:
                continue
            upper = instance.upper()
            if not upper.startswith(
                ("BTH\\", "BTHENUM\\", "BTHHFENUM\\", "BTHLE\\", "BTHLEDEVICE\\")
            ):
                continue
            cid = read_prop_guid(dev_info, dev_data, DEVPKEY_Device_ContainerId)
            if cid is None:
                continue
            if rfcomm.paused_hid_compat(blocked, cid):
                continue
            group = groups.setdefault(cid, _BtGroup(cid))
            if upper.startswith("BTH\\MS_"):
                group.is_system_adapter = True
                continue
            connected = read_prop_u8(dev_info, dev_data, DEVPKEY_DEVICE_IS_CONNECTED)
            if connected != 0:
                group.connected = True
                group.classic_addr = group.classic_addr or _classic_address(upper)
            elif upper.startswith(("BTHENUM\\DEV_", "BTHLE\\DEV_")):
                group.explicitly_disconnected = True
            batt = read_prop_u8(dev_info, dev_data, DEVPKEY_BLUETOOTH_BATTERY)
            if batt is not None and batt <= 100:
                group.battery = batt
            if group.cod is None:
                cod = read_prop_u32(
                    dev_info, dev_data, DEVPKEY_BLUETOOTH_CLASS_OF_DEVICE
                )
                if cod not in (None, 0):
                    group.cod = cod
            cls = read_prop_string(dev_info, dev_data, DEVPKEY_Device_Class)
            if (
                cls
                and cls.lower() in ("media", "audioendpoint")
                or upper.startswith("BTHHFENUM\\")
            ):
                group.has_audio_node = True
            name = read_prop_string(
                dev_info, dev_data, DEVPKEY_Device_FriendlyName
            ) or read_prop_string(dev_info, dev_data, DEVPKEY_Device_DeviceDesc)
            if name:
                is_root = upper.startswith(("BTHENUM\\DEV_", "BTHLE\\DEV_"))
                if is_root and not is_noise_name(name):
                    group.primary_name = name
                elif group.fallback_name is None and not is_noise_name(name):
                    group.fallback_name = name
    finally:
        SetupDiDestroyDeviceInfoList(dev_info)

    out: list[DeviceBattery] = []
    for group in groups.values():
        if group.is_system_adapter:
            continue
        if group.battery is None:
            pct = gatt_batteries.get(group.container_id)
            if pct is not None:
                group.battery = pct
                group.connected = True
        if not group.connected and not group.explicitly_disconnected:
            continue
        name = group.primary_name or group.fallback_name
        if name is None or is_noise_name(name):
            continue
        vendor_reading = None
        if group.connected and group.classic_addr is not None:
            from . import nothing_ear, sony_headphones

            vendor_reading = (
                sony_headphones.read(group.classic_addr, name)
                or nothing_ear.read(group.classic_addr, name)
                or _galaxy_buds_reading(group.classic_addr, name)
            )
        kind = classify_bt_device(name, group.cod, group.has_audio_node)
        if group.battery is None and kind == DeviceKind.Phone:
            continue
        percent = None
        status = ChargeStatus.Disconnected
        battery_parts: BatteryParts | None = None
        if group.connected:
            if vendor_reading is not None:
                pct, st, parts = vendor_reading
                percent = pct
                status = st
                battery_parts = parts
            else:
                percent = group.battery
                status = ChargeStatus.Discharging
        else:
            percent = None
            status = ChargeStatus.Disconnected
        out.append(
            DeviceBattery.create(
                f"bt:{group.container_id}",
                name,
                kind,
                ConnectionType.Bluetooth,
                percent,
                status,
                container_id=group.container_id,
                battery_parts=battery_parts,
            )
        )
    return out


def _galaxy_buds_reading(address: int, name: str):
    from .galaxy_buds import read as galaxy_read

    parts = galaxy_read(address, name)
    if parts is None:
        return None
    earbud = parts.lowest_earbud() or parts.case
    if earbud is None:
        return None
    pct, charging = earbud
    status = ChargeStatus.Charging if charging else ChargeStatus.Unknown
    return pct, status, parts
