from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import threading
from abc import ABC, abstractmethod
from collections.abc import Callable, Sequence
from dataclasses import dataclass

if ctypes.WinDLL is not None:
    _kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    _hid = ctypes.WinDLL("hid.dll", use_last_error=True)
    _setupapi = ctypes.WinDLL("setupapi", use_last_error=True)
else:
    _kernel32 = _hid = _setupapi = None


@dataclass(frozen=True)
class HidDevice:
    path: str
    vid: int
    pid: int
    usage_page: int
    usage: int
    input_len: int
    output_len: int
    feature_len: int
    product: str
    container_id: str | None = None

    @property
    def physical_key(self) -> str:
        return self.container_id or self.path

    def stable_id(self, model_id: str) -> str:
        value = 0xCBF29CE484222325
        for byte in self.physical_key.lower().encode():
            value ^= byte
            value = (value * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
        return f"{model_id}@{value:016x}"


class HidChannel(ABC):
    @abstractmethod
    def read_overlapped(self, buffer: bytearray | list[int], timeout_ms: int) -> int | None:
        raise NotImplementedError

    @abstractmethod
    def write_overlapped(self, data: bytes, timeout_ms: int) -> bool:
        raise NotImplementedError

    @abstractmethod
    def get_feature(self, buffer: bytearray | list[int]) -> bool:
        raise NotImplementedError

    @abstractmethod
    def set_feature(self, data: bytes) -> bool:
        raise NotImplementedError

    def flush_queue(self) -> bool:
        return True


class Transport(ABC):
    @abstractmethod
    def enumerate(self) -> list[HidDevice]:
        raise NotImplementedError

    @abstractmethod
    def open_read(self, device: HidDevice) -> HidChannel:
        raise NotImplementedError

    @abstractmethod
    def open_feature(self, device: HidDevice) -> HidChannel:
        raise NotImplementedError

    @abstractmethod
    def open_rw_overlapped(self, device: HidDevice) -> HidChannel:
        raise NotImplementedError


class ScriptedTransport(Transport):
    def __init__(
        self,
        devices: Sequence[HidDevice],
        script: Callable[[HidDevice, str, bytes], bytes | None] | None = None,
    ) -> None:
        self.devices = list(devices)
        self.script = script

    def enumerate(self) -> list[HidDevice]:
        return list(self.devices)

    def _channel(self, device: HidDevice, mode: str) -> _FakeChannel:
        return _FakeChannel(self, device, mode)

    def open_read(self, device: HidDevice) -> HidChannel:
        return self._channel(device, "read")

    def open_feature(self, device: HidDevice) -> HidChannel:
        return self._channel(device, "feature")

    def open_rw_overlapped(self, device: HidDevice) -> HidChannel:
        return self._channel(device, "rw")


class _FakeChannel(HidChannel):
    def __init__(
        self,
        transport: ScriptedTransport,
        device: HidDevice,
        mode: str,
    ) -> None:
        self._transport = transport
        self._device = device
        self._mode = mode
        self._last = b""

    def read_overlapped(
        self, buffer: bytearray | list[int], timeout_ms: int
    ) -> int | None:
        if self._mode == "feature":
            reply = self._transport.script(self._device, "feature", self._last) if self._transport.script else None
        elif self._mode == "rw":
            reply = self._transport.script(self._device, "rw", self._last) if self._transport.script else None
        else:
            reply = self._transport.script(self._device, "read", self._last) if self._transport.script else None
        if reply is None:
            return None
        size = min(len(buffer), len(reply))
        if isinstance(buffer, bytearray):
            buffer[:size] = reply[:size]
        else:
            for index in range(size):
                buffer[index] = reply[index]
        return size

    def write_overlapped(self, data: bytes, timeout_ms: int) -> bool:
        self._last = data
        return True

    def get_feature(self, buffer: bytearray | list[int]) -> bool:
        reply = self._transport.script(self._device, "feature", bytes(buffer)) if self._transport.script else None
        if reply is None:
            return False
        size = min(len(buffer), len(reply))
        if isinstance(buffer, bytearray):
            buffer[:size] = reply[:size]
        else:
            for index in range(size):
                buffer[index] = reply[index]
        return True

    def set_feature(self, data: bytes) -> bool:
        self._last = data
        return True


class WindowsHidTransport(Transport):
    def __init__(self) -> None:
        if _kernel32 is None:
            raise OSError("Windows HID transport is unavailable")
        self._lock = threading.Lock()
        self._handles: dict[str, int] = {}
        self._events: dict[str, int] = {}

    def enumerate(self) -> list[HidDevice]:
        if _kernel32 is None:
            return []
        guid = GUID()
        if not _hid.HidD_GetHidGuid(ctypes.byref(guid)):
            return []
        list_handle = _setupapi.SetupDiGetClassDevsW(
            ctypes.byref(guid), None, None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE
        )
        if list_handle == INVALID_HANDLE_VALUE:
            return []
        result: list[HidDevice] = []
        index = 0
        try:
            while True:
                interface_data = SP_DEVICE_INTERFACE_DATA()
                interface_data.cbSize = ctypes.sizeof(SP_DEVICE_INTERFACE_DATA)
                if not _setupapi.SetupDiEnumDeviceInterfaces(
                    list_handle, None, ctypes.byref(guid), index, ctypes.byref(interface_data)
                ):
                    break
                index += 1
                required = wt.DWORD(0)
                _setupapi.SetupDiGetDeviceInterfaceDetailW(
                    list_handle,
                    ctypes.byref(interface_data),
                    None,
                    0,
                    ctypes.byref(required),
                    None,
                )
                if required.value < ctypes.sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W):
                    continue
                raw = (ctypes.c_ubyte * ((required.value + 3) // 4 * 4))()
                detail = ctypes.cast(raw, ctypes.POINTER(SP_DEVICE_INTERFACE_DETAIL_DATA_W))
                detail.contents.cbSize = ctypes.sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W)
                device_info = SP_DEVINFO_DATA()
                device_info.cbSize = ctypes.sizeof(SP_DEVINFO_DATA)
                if not _setupapi.SetupDiGetDeviceInterfaceDetailW(
                    list_handle,
                    ctypes.byref(interface_data),
                    detail,
                    required,
                    None,
                    ctypes.byref(device_info),
                ):
                    continue
                path = _wide_string(detail.contents.DevicePath)
                handle = _kernel32.CreateFileW(
                    ctypes.c_wchar_p(path),
                    0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    0,
                    None,
                )
                if handle == INVALID_HANDLE_VALUE:
                    continue
                attributes = HIDD_ATTRIBUTES()
                attributes.Size = ctypes.sizeof(HIDD_ATTRIBUTES)
                valid = _hid.HidD_GetAttributes(handle, ctypes.byref(attributes)) != 0
                preparsed = ctypes.c_void_p()
                caps = HIDP_CAPS()
                if valid and _hid.HidD_GetPreparsedData(handle, ctypes.byref(preparsed)):
                    _hid.HidP_GetCaps(preparsed, ctypes.byref(caps))
                    _hid.HidD_FreePreparsedData(preparsed)
                product = ""
                product_buffer = (wt.WCHAR * 128)()
                if _hid.HidD_GetProductString(
                    handle,
                    ctypes.cast(product_buffer, ctypes.c_void_p),
                    len(product_buffer) * 2,
                ):
                    product = _wide_string(product_buffer)
                _kernel32.CloseHandle(handle)
                if not valid:
                    continue
                container = None
                property_key = DEVPKEY_Device_ContainerId()
                property_type = wt.DWORD()
                required_size = wt.DWORD(0)
                guid_buffer = GUID()
                if _setupapi.SetupDiGetDevicePropertyW(
                    list_handle,
                    ctypes.byref(device_info),
                    ctypes.byref(property_key),
                    ctypes.byref(property_type),
                    ctypes.byref(guid_buffer),
                    ctypes.sizeof(GUID),
                    ctypes.byref(required_size),
                    0,
                ):
                    container = _guid_string(guid_buffer)
                result.append(
                    HidDevice(
                        path=path,
                        vid=attributes.VendorID,
                        pid=attributes.ProductID,
                        usage_page=caps.UsagePage,
                        usage=caps.Usage,
                        input_len=caps.InputReportByteLength,
                        output_len=caps.OutputReportByteLength,
                        feature_len=caps.FeatureReportByteLength,
                        product=product,
                        container_id=container,
                    )
                )
        finally:
            _setupapi.SetupDiDestroyDeviceInfoList(list_handle)
        return result

    def _handle(self, device: HidDevice, access: int, overlapped: bool) -> int:
        key = f"{device.path}:{access}:{overlapped}"
        with self._lock:
            handle = self._handles.get(key)
            if handle is None:
                flags = FILE_FLAG_OVERLAPPED if overlapped else 0
                handle = _kernel32.CreateFileW(
                    ctypes.c_wchar_p(device.path),
                    access,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    flags,
                    None,
                )
                if handle == INVALID_HANDLE_VALUE:
                    raise OSError(ctypes.get_last_error(), "Cannot open HID device")
                self._handles[key] = handle
                self._events[key] = _kernel32.CreateEventW(None, True, False, None)
            return handle

    def _event(self, key: str) -> int:
        with self._lock:
            return self._events[key]

    def _drop(self, key: str) -> None:
        with self._lock:
            handle = self._handles.pop(key, None)
            event = self._events.pop(key, None)
            if handle is not None and handle != INVALID_HANDLE_VALUE:
                _kernel32.CloseHandle(handle)
            if event is not None:
                _kernel32.CloseHandle(event)

    def open_read(self, device: HidDevice) -> HidChannel:
        return _WindowsChannel(self, device, "read", GENERIC_READ, False)

    def open_feature(self, device: HidDevice) -> HidChannel:
        return _WindowsChannel(self, device, "feature", 0, False)

    def open_rw_overlapped(self, device: HidDevice) -> HidChannel:
        return _WindowsChannel(self, device, "rw", GENERIC_READ | GENERIC_WRITE, True)


class _WindowsChannel(HidChannel):
    def __init__(
        self,
        transport: WindowsHidTransport,
        device: HidDevice,
        mode: str,
        access: int,
        overlapped: bool,
    ) -> None:
        self._transport = transport
        self._device = device
        self._mode = mode
        self._handle = transport._handle(device, access, overlapped)
        self._key = f"{device.path}:{access}:{overlapped}"

    def _wait(self, event: int, timeout_ms: int) -> bool:
        if timeout_ms <= 0:
            return _kernel32.WaitForSingleObject(event, 0) == WAIT_OBJECT_0
        return _kernel32.WaitForSingleObject(event, timeout_ms) == WAIT_OBJECT_0

    def _complete(self, overlapped: OVERLAPPED, transferred: wt.DWORD, timeout_ms: int) -> bool:
        if not _kernel32.GetOverlappedResult(
            self._handle,
            ctypes.byref(overlapped),
            ctypes.byref(transferred),
            False,
        ):
            error = ctypes.get_last_error()
            if error == ERROR_IO_PENDING:
                if not self._wait(self._transport._event(self._key), timeout_ms):
                    _kernel32.CancelIoEx(self._handle, ctypes.byref(overlapped))
                    return False
                if not _kernel32.GetOverlappedResult(
                    self._handle,
                    ctypes.byref(overlapped),
                    ctypes.byref(transferred),
                    False,
                ):
                    return False
            return False
        return True

    def read_overlapped(
        self, buffer: bytearray | list[int], timeout_ms: int
    ) -> int | None:
        size = len(buffer)
        overlapped = OVERLAPPED()
        overlapped.hEvent = self._transport._event(self._key)
        view = (ctypes.c_ubyte * size).from_buffer(buffer)
        transferred = wt.DWORD(0)
        immediate = _kernel32.ReadFile(
            self._handle,
            view,
            size,
            ctypes.byref(transferred),
            ctypes.byref(overlapped),
        )
        if not immediate and ctypes.get_last_error() != ERROR_IO_PENDING:
            return None
        if not self._complete(overlapped, transferred, timeout_ms):
            return None
        count = min(size, transferred.value)
        if isinstance(buffer, bytearray):
            buffer[:count] = bytes(view[:count])
        else:
            for index in range(count):
                buffer[index] = view[index]
        return count

    def write_overlapped(self, data: bytes, timeout_ms: int) -> bool:
        size = len(data)
        overlapped = OVERLAPPED()
        overlapped.hEvent = self._transport._event(self._key)
        view = (ctypes.c_ubyte * size).from_buffer_copy(data)
        transferred = wt.DWORD(0)
        immediate = _kernel32.WriteFile(
            self._handle,
            view,
            size,
            ctypes.byref(transferred),
            ctypes.byref(overlapped),
        )
        if not immediate and ctypes.get_last_error() != ERROR_IO_PENDING:
            return False
        if not self._complete(overlapped, transferred, timeout_ms):
            return False
        return transferred.value == size

    def get_feature(self, buffer: bytearray | list[int]) -> bool:
        view = (ctypes.c_ubyte * len(buffer)).from_buffer(buffer)
        return _hid.HidD_GetFeature(
            self._handle, ctypes.cast(view, ctypes.c_void_p), len(buffer)
        ) != 0

    def set_feature(self, data: bytes) -> bool:
        return _hid.HidD_SetFeature(
            self._handle, ctypes.cast(data, ctypes.c_void_p), len(data)
        ) != 0


def _wide_string(value: ctypes.Array | str) -> str:
    if isinstance(value, str):
        return value
    chars = []
    for char in value:
        if char == 0:
            break
        chars.append(char)
    return "".join(chars).strip()


def _guid_string(guid: GUID) -> str:
    return (
        f"{guid.Data1:08x}-{guid.Data2:04x}-{guid.Data3:04x}-"
        f"{guid.Data4[0]:02x}{guid.Data4[1]:02x}-"
        f"{guid.Data4[2]:02x}{guid.Data4[3]:02x}"
        f"{guid.Data4[4]:02x}{guid.Data4[5]:02x}"
        f"{guid.Data4[6]:02x}{guid.Data4[7]:02x}"
    )


class OVERLAPPED(ctypes.Structure):
    _fields_ = [
        ("Internal", ctypes.c_void_p),
        ("InternalHigh", ctypes.c_void_p),
        ("Offset", wt.DWORD),
        ("OffsetHigh", wt.DWORD),
        ("hEvent", wt.HANDLE),
    ]


class GUID(ctypes.Structure):
    _fields_ = [
        ("Data1", wt.DWORD),
        ("Data2", wt.WORD),
        ("Data3", wt.WORD),
        ("Data4", ctypes.c_ubyte * 8),
    ]


class HIDP_LINK_COLLECTION_HEADER(ctypes.Structure):
    _fields_ = [
        ("UsagePage", wt.WORD),
        ("Usage", wt.WORD),
        ("Location", wt.USHORT),
        ("Flags", wt.USHORT),
        ("LinkCollectionIndex", wt.USHORT),
    ]


class HIDP_CAPS(ctypes.Structure):
    _fields_ = [
        ("Signature", wt.WORD),
        ("Version", wt.WORD),
        ("Country", ctypes.c_ubyte),
        ("NumDescriptors", ctypes.c_ubyte),
        ("DescriptorKind", ctypes.c_ubyte),
        ("UsagePage", wt.WORD),
        ("Usage", wt.WORD),
        ("Locator", wt.WORD),
        ("HardwareType", ctypes.c_ubyte),
        ("BitCount", ctypes.c_ubyte),
        ("NrNumLinkCollections", ctypes.c_ubyte),
        ("NrInputButtonPairs", ctypes.c_ubyte),
        ("FeatureReportByteLength", ctypes.c_ubyte),
        ("InputReportByteLength", ctypes.c_ubyte),
        ("OutputReportByteLength", ctypes.c_ubyte),
        ("FeaturePacketDescriptionLength", wt.WORD),
        ("InputPacketDescriptionLength", wt.WORD),
        ("OutputPacketDescriptionLength", wt.WORD),
        ("LinkCollection", HIDP_LINK_COLLECTION_HEADER * 1),
    ]


class HIDD_ATTRIBUTES(ctypes.Structure):
    _fields_ = [
        ("Size", wt.DWORD),
        ("VendorID", wt.WORD),
        ("ProductID", wt.WORD),
        ("VersionNumber", wt.WORD),
    ]


class SP_DEVICE_INTERFACE_DATA(ctypes.Structure):
    _fields_ = [
        ("cbSize", wt.DWORD),
        ("InterfaceClassGuid", GUID),
        ("Flags", wt.DWORD),
        ("Reserved", wt.DWORD),
    ]


class SP_DEVICE_INTERFACE_DETAIL_DATA_W(ctypes.Structure):
    _fields_ = [("cbSize", wt.DWORD), ("DevicePath", wt.WCHAR * 1)]


class SP_DEVINFO_DATA(ctypes.Structure):
    _fields_ = [
        ("cbSize", wt.DWORD),
        ("Reserved", ctypes.c_void_p),
        ("ClassGuid", GUID),
        ("DevInst", wt.DWORD),
        ("DriverDate", wt.FILETIME),
        ("DriverVersion", wt.ULONG),
        ("Description", wt.WCHAR * 256),
        ("Manufacturer", wt.WCHAR * 256),
        ("FriendlyName", wt.WCHAR * 256),
        ("LocationInfo", wt.WCHAR * 256),
        ("PhysDevicePath", wt.WCHAR * 256),
        ("Service", wt.WCHAR * 256),
    ]


class DEVPKEY_Device_ContainerId(ctypes.Structure):
    _fields_ = [("fmtid", GUID), ("pid", wt.DWORD)]


DIGCF_PRESENT = 0x00000002
DIGCF_DEVICEINTERFACE = 0x00000010
GENERIC_READ = 0x80000000
GENERIC_WRITE = 0x40000000
FILE_SHARE_READ = 0x00000001
FILE_SHARE_WRITE = 0x00000002
OPEN_EXISTING = 3
FILE_FLAG_OVERLAPPED = 0x40000000
INVALID_HANDLE_VALUE = ctypes.c_void_p(-1).value
WAIT_OBJECT_0 = 0
WAIT_TIMEOUT = 258
ERROR_IO_PENDING = 997

_kernel32.CreateFileW.argtypes = [
    wt.LPCWSTR,
    wt.DWORD,
    wt.DWORD,
    ctypes.c_void_p,
    wt.DWORD,
    wt.DWORD,
    wt.HANDLE,
]
_kernel32.CreateFileW.restype = wt.HANDLE
_kernel32.CloseHandle.argtypes = [wt.HANDLE]
_kernel32.CloseHandle.restype = wt.BOOL
_kernel32.CreateEventW.argtypes = [ctypes.c_void_p, wt.BOOL, wt.BOOL, wt.LPCWSTR]
_kernel32.CreateEventW.restype = wt.HANDLE
_kernel32.WaitForSingleObject.argtypes = [wt.HANDLE, wt.DWORD]
_kernel32.WaitForSingleObject.restype = wt.DWORD
_kernel32.ReadFile.argtypes = [
    wt.HANDLE,
    ctypes.c_void_p,
    wt.DWORD,
    ctypes.POINTER(wt.DWORD),
    ctypes.POINTER(OVERLAPPED),
]
_kernel32.ReadFile.restype = wt.BOOL
_kernel32.WriteFile.argtypes = [
    wt.HANDLE,
    ctypes.c_void_p,
    wt.DWORD,
    ctypes.POINTER(wt.DWORD),
    ctypes.POINTER(OVERLAPPED),
]
_kernel32.WriteFile.restype = wt.BOOL
_kernel32.GetOverlappedResult.argtypes = [
    wt.HANDLE,
    ctypes.POINTER(OVERLAPPED),
    ctypes.POINTER(wt.DWORD),
    wt.BOOL,
]
_kernel32.GetOverlappedResult.restype = wt.BOOL
_kernel32.CancelIoEx.argtypes = [wt.HANDLE, ctypes.POINTER(OVERLAPPED)]
_kernel32.CancelIoEx.restype = wt.BOOL

_hid.HidD_GetHidGuid.argtypes = [ctypes.POINTER(GUID)]
_hid.HidD_GetHidGuid.restype = wt.BOOL
_hid.HidD_GetAttributes.argtypes = [wt.HANDLE, ctypes.POINTER(HIDD_ATTRIBUTES)]
_hid.HidD_GetAttributes.restype = wt.BOOL
_hid.HidD_GetPreparsedData.argtypes = [wt.HANDLE, ctypes.POINTER(ctypes.c_void_p)]
_hid.HidD_GetPreparsedData.restype = wt.BOOL
_hid.HidD_FreePreparsedData.argtypes = [ctypes.c_void_p]
_hid.HidD_FreePreparsedData.restype = None
_hid.HidP_GetCaps.argtypes = [ctypes.c_void_p, ctypes.POINTER(HIDP_CAPS)]
_hid.HidP_GetCaps.restype = wt.DWORD
_hid.HidD_GetProductString.argtypes = [
    wt.HANDLE,
    ctypes.c_void_p,
    wt.DWORD,
]
_hid.HidD_GetProductString.restype = wt.BOOL
_hid.HidD_GetFeature.argtypes = [wt.HANDLE, ctypes.c_void_p, wt.DWORD]
_hid.HidD_GetFeature.restype = wt.BOOL
_hid.HidD_SetFeature.argtypes = [wt.HANDLE, ctypes.c_void_p, wt.DWORD]
_hid.HidD_SetFeature.restype = wt.BOOL

_setupapi.SetupDiGetClassDevsW.argtypes = [
    ctypes.POINTER(GUID),
    ctypes.c_void_p,
    wt.HANDLE,
    wt.DWORD,
]
_setupapi.SetupDiGetClassDevsW.restype = wt.HANDLE
_setupapi.SetupDiEnumDeviceInterfaces.argtypes = [
    wt.HANDLE,
    ctypes.c_void_p,
    ctypes.POINTER(GUID),
    wt.DWORD,
    ctypes.POINTER(SP_DEVICE_INTERFACE_DATA),
]
_setupapi.SetupDiEnumDeviceInterfaces.restype = wt.BOOL
_setupapi.SetupDiGetDeviceInterfaceDetailW.argtypes = [
    wt.HANDLE,
    ctypes.POINTER(SP_DEVICE_INTERFACE_DATA),
    ctypes.c_void_p,
    wt.DWORD,
    ctypes.POINTER(wt.DWORD),
    ctypes.c_void_p,
]
_setupapi.SetupDiGetDeviceInterfaceDetailW.restype = wt.BOOL
_setupapi.SetupDiDestroyDeviceInfoList.argtypes = [wt.HANDLE]
_setupapi.SetupDiDestroyDeviceInfoList.restype = wt.BOOL
_setupapi.SetupDiGetDevicePropertyW.argtypes = [
    wt.HANDLE,
    ctypes.POINTER(SP_DEVINFO_DATA),
    ctypes.c_void_p,
    ctypes.POINTER(wt.DWORD),
    ctypes.c_void_p,
    wt.DWORD,
    ctypes.POINTER(wt.DWORD),
    wt.DWORD,
]
_setupapi.SetupDiGetDevicePropertyW.restype = wt.BOOL