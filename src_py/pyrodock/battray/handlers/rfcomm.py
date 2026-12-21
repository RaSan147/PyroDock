from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
from ctypes import POINTER, byref, c_void_p, cast, pointer
from dataclasses import dataclass
from typing import Self

from ..model import physical_id_hash

_ws2 = ctypes.WinDLL("ws2_32", use_last_error=True)
_kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)

AF_BTH = 32
BTHPROTO_RFCOMM = 3
SOCK_STREAM = 1
SOL_SOCKET = 0xFFFF
SO_ERROR = 0x1007
FIONBIO = 0x8004667E
INVALID_SOCKET = c_void_p(-1).value
SOCKET_ERROR = -1
WSAEWOULDBLOCK = 10035
SOCKET = c_void_p


class WSADATA(ctypes.Structure):
    _fields_ = [
        ("wVersion", wt.WORD),
        ("wHighVersion", wt.WORD),
        ("szDescription", wt.CHAR * 257),
        ("szSystemStatus", wt.CHAR * 129),
        ("iMaxSockets", wt.UINT),
        ("iMaxUdpDg", wt.UINT),
        ("lpVendorInfo", ctypes.c_char_p),
    ]


class TIMEVAL(ctypes.Structure):
    _fields_ = [("tv_sec", wt.LONG), ("tv_usec", wt.LONG)]


class FD_SET(ctypes.Structure):
    _fields_ = [("fd_count", wt.UINT), ("fd_array", SOCKET * 1)]


class GUID(ctypes.Structure):
    _fields_ = [
        ("Data1", wt.DWORD),
        ("Data2", wt.WORD),
        ("Data3", wt.WORD),
        ("Data4", ctypes.c_ubyte * 8),
    ]


class SOCKADDR_BTH(ctypes.Structure):
    _fields_ = [
        ("addressFamily", wt.USHORT),
        ("btAddr", ctypes.c_ulonglong),
        ("serviceClassId", GUID),
        ("port", wt.ULONG),
    ]


class Winsock:
    def __init__(self) -> None:
        data = WSADATA()
        if _ws2.WSAStartup(0x0202, byref(data)) != 0:
            raise OSError("WSAStartup failed")

    def close(self) -> None:
        _ws2.WSACleanup()

    def __enter__(self) -> Self:
        return self

    def __exit__(self, *args) -> None:
        self.close()

    def connect(self, address: int, service: GUID, deadline_ms: int) -> Socket | None:
        return Socket.connect(address, service, deadline_ms)


@dataclass
class Socket:
    raw: int

    def close(self) -> None:
        if self.raw != INVALID_SOCKET and self.raw != SOCKET_ERROR:
            _ws2.closesocket(self.raw)

    def __enter__(self) -> Self:
        return self

    def __exit__(self, *args) -> None:
        self.close()

    def _wait(self, writable: bool, deadline_ms: int) -> bool:
        now = _kernel32.GetTickCount64()
        remaining = deadline_ms - now
        if remaining <= 0:
            return False
        timeout = TIMEVAL(tv_sec=remaining // 1000, tv_usec=(remaining % 1000) * 1000)
        fd_set = FD_SET()
        fd_set.fd_count = 1
        fd_set.fd_array[0] = self.raw
        read_ptr = None if writable else byref(fd_set)
        write_ptr = byref(fd_set) if writable else None
        result = _ws2.select(0, read_ptr, write_ptr, None, byref(timeout))
        return result == 1

    @staticmethod
    def connect(address: int, service: GUID, deadline_ms: int) -> Socket | None:
        if _kernel32.GetTickCount64() >= deadline_ms:
            return None
        raw = _ws2.socket(AF_BTH, SOCK_STREAM, BTHPROTO_RFCOMM)
        if raw == INVALID_SOCKET or raw == SOCKET_ERROR:
            return None
        nonblocking = ctypes.c_ulong(1)
        if _ws2.ioctlsocket(raw, FIONBIO, byref(nonblocking)) != 0:
            _ws2.closesocket(raw)
            return None
        target = SOCKADDR_BTH(
            addressFamily=AF_BTH,
            btAddr=address,
            serviceClassId=service,
            port=0,
        )
        target_ptr = cast(pointer(target), POINTER(SOCKADDR_BTH))
        if (
            _ws2.connect(
                raw,
                cast(target_ptr, POINTER(ctypes.c_byte)),
                ctypes.c_int(ctypes.sizeof(SOCKADDR_BTH)),
            )
            != 0
        ):
            if _ws2.WSAGetLastError() != WSAEWOULDBLOCK or not Socket(raw)._wait(
                True, deadline_ms
            ):
                _ws2.closesocket(raw)
                return None
            error = wt.c_int(0)
            length = wt.c_int(ctypes.sizeof(error))
            if (
                _ws2.getsockopt(
                    raw,
                    SOL_SOCKET,
                    SO_ERROR,
                    cast(byref(error), POINTER(ctypes.c_byte)),
                    byref(length),
                )
                != 0
                or error.value != 0
            ):
                _ws2.closesocket(raw)
                return None
        return Socket(raw)

    def receive(self, buffer: bytearray, deadline_ms: int) -> int | None:
        if not self._wait(False, deadline_ms):
            return None
        size = _ws2.recv(self.raw, buffer, len(buffer), 0)
        if size <= 0:
            return None
        return size

    def send_all(self, data: bytes, deadline_ms: int) -> bool:
        view = memoryview(data)
        while view:
            if not self._wait(True, deadline_ms):
                return False
            sent = _ws2.send(self.raw, bytes(view), len(view), 0)
            if sent <= 0:
                return False
            view = view[sent:]
        return True


def paused_hid_compat(blocked, container_id: str) -> bool:
    if not blocked:
        return False
    digest = f"{physical_id_hash(container_id):016x}"
    hid_id = f"hid:{digest}"
    return (
        hid_id in blocked
        or f"{hid_id}:255" in blocked
        or f"{hid_id}:hs" in blocked
        or container_id in blocked
    )


_ws2.WSAStartup.argtypes = [wt.WORD, POINTER(WSADATA)]
_ws2.WSAStartup.restype = wt.INT
_ws2.WSACleanup.argtypes = []
_ws2.WSACleanup.restype = wt.INT
_ws2.socket.argtypes = [wt.INT, wt.INT, wt.INT]
_ws2.socket.restype = SOCKET
_ws2.closesocket.argtypes = [SOCKET]
_ws2.closesocket.restype = wt.INT
_ws2.ioctlsocket.argtypes = [SOCKET, wt.DWORD, POINTER(ctypes.c_ulong)]
_ws2.ioctlsocket.restype = wt.INT
_ws2.connect.argtypes = [SOCKET, POINTER(ctypes.c_byte), wt.INT]
_ws2.connect.restype = wt.INT
_ws2.WSAGetLastError.argtypes = []
_ws2.WSAGetLastError.restype = wt.INT
_ws2.getsockopt.argtypes = [
    SOCKET,
    wt.INT,
    wt.INT,
    POINTER(ctypes.c_byte),
    POINTER(wt.INT),
]
_ws2.getsockopt.restype = wt.INT
_ws2.select.argtypes = [
    wt.INT,
    POINTER(FD_SET),
    POINTER(FD_SET),
    POINTER(FD_SET),
    POINTER(TIMEVAL),
]
_ws2.select.restype = wt.INT
_ws2.recv.argtypes = [SOCKET, POINTER(ctypes.c_ubyte), wt.INT, wt.INT]
_ws2.recv.restype = wt.INT
_ws2.send.argtypes = [SOCKET, POINTER(ctypes.c_ubyte), wt.INT, wt.INT]
_ws2.send.restype = wt.INT
_kernel32.GetTickCount64.argtypes = []
_kernel32.GetTickCount64.restype = ctypes.c_ulonglong
