from __future__ import annotations

import unittest

from PySide6.QtWidgets import QApplication, QLabel

from pyrodock.battray.handlers import (
    asus,
    bluetooth,
    community,
    compx,
    corsair,
    galaxy_buds,
    hyperx,
    meetion,
    nothing_ear,
    rfcomm,
    sonix,
    sony,
    sony_headphones,
    steelseries,
    wake_events,
)
from pyrodock.battray.hid import HidDevice, ScriptedTransport
from pyrodock.battray.history import BatteryHistory, HistoryEntry
from pyrodock.battray.model import (
    BatteryParts,
    ChargeStatus,
    ConnectionType,
    DeviceBattery,
    DeviceKind,
    deduplicate_physical_devices,
)
from pyrodock.battray.poller import DevicePoller
from pyrodock.plugins.devices.plugin import DeviceList, DevicesPlugin
from pyrodock.ui.widgets import Tile


def device(**kwargs) -> HidDevice:
    values = {
        "path": "test",
        "vid": 0x1234,
        "pid": 0x5678,
        "usage_page": 0xFFC0,
        "usage": 0x0001,
        "input_len": 64,
        "output_len": 64,
        "feature_len": 0,
        "product": "Test",
        "container_id": "test-container",
    }
    values.update(kwargs)
    return HidDevice(**values)


class BattrayModelTests(unittest.TestCase):
    def test_json_round_trip(self):
        device = DeviceBattery.create(
            "hid:test",
            "Test Mouse",
            DeviceKind.Mouse,
            ConnectionType.Wireless24G,
            42,
            ChargeStatus.Discharging,
            eta_minutes=120,
            since_charge_mins=30,
            battery_parts=BatteryParts(left=(40, False), right=(45, False)),
            history_points=[100, 90, 80],
        )
        payload = device.json_dict(updated="12:00:00", version="2.15.4")
        self.assertEqual(payload["percent"], 42)
        self.assertEqual(payload["eta_minutes"], 120)
        self.assertEqual(payload["eta_type"], "estimated")
        restored = DeviceBattery.from_json(payload)
        self.assertIsNotNone(restored)
        assert restored is not None
        self.assertEqual(restored.percent, 42)
        self.assertEqual(restored.battery_parts, BatteryParts(left=(40, False), right=(45, False)))

    def test_merge_prefers_and_combines_earbud_parts(self):
        left = DeviceBattery.create(
            "hid:test",
            "Buds",
            DeviceKind.Headset,
            ConnectionType.Bluetooth,
            80,
            ChargeStatus.Discharging,
            battery_parts=BatteryParts(left=(80, False)),
        )
        right = DeviceBattery.create(
            "hid:test",
            "Buds",
            DeviceKind.Headset,
            ConnectionType.Bluetooth,
            85,
            ChargeStatus.Discharging,
            battery_parts=BatteryParts(right=(95, False)),
        )
        merged = deduplicate_physical_devices([left, right])
        self.assertEqual(len(merged), 1)
        self.assertEqual(merged[0].percent, 80)
        self.assertEqual(merged[0].battery_parts, BatteryParts(left=(80, False), right=(95, False)))

    def test_assign_physical_ids_for_bt_container(self):
        device = DeviceBattery.create(
            "bt:0000000000000001",
            "Buds",
            DeviceKind.Headset,
            ConnectionType.Bluetooth,
            50,
            ChargeStatus.Discharging,
            container_id="00000000-0000-0000-0000-000000000001",
        )
        from pyrodock.battray.model import assign_physical_ids

        assign_physical_ids([device])
        self.assertTrue(device.id.startswith("hid:"))


class BattrayHistoryTests(unittest.TestCase):
    def test_charge_eta_and_since_charge(self):
        history = BatteryHistory()
        now = 1_000_000
        eta, since, spark = history.record_and_compute(
            "device:test",
            DeviceKind.Mouse,
            "Test Mouse",
            now,
            30,
            ChargeStatus.Charging,
        )
        self.assertEqual(eta.minutes if eta else None, 70)
        self.assertIsNone(since)
        self.assertEqual(spark, [(now, 30)])

        eta, since, spark = history.record_and_compute(
            "device:test",
            DeviceKind.Mouse,
            "Test Mouse",
            now + 1_800,
            20,
            ChargeStatus.Discharging,
        )
        self.assertIsNotNone(eta)
        self.assertGreaterEqual(eta.minutes, 1)
        self.assertIsNotNone(since)
        self.assertEqual(spark[-1], (now + 1_800, 20))

    def test_ini_round_trip(self):
        history = BatteryHistory()
        history.entries["device:test"] = HistoryEntry(
            last_charged=123,
            drain_rate=1.5,
            samples=[(100, 80)],
        )
        text = history.to_ini()
        restored = BatteryHistory.parse_ini(text)
        self.assertEqual(restored.entries["device:test"].last_charged, 123)
        self.assertEqual(restored.entries["device:test"].samples, [(100, 80)])


class BattrayProviderTests(unittest.TestCase):
    def test_asus_direct_discrete_and_carry(self):
        packet = bytearray(65)
        packet[1] = 0x12
        packet[2] = 0x07
        packet[5] = 74
        packet[10] = 0
        self.assertEqual(asus._parse_mouse(packet, asus.DIRECT), (74, ChargeStatus.Discharging))
        packet[10] = 1
        self.assertEqual(asus._parse_mouse(packet, asus.DIRECT), (74, ChargeStatus.Charging))

        discrete = bytearray(packet)
        discrete[5] = 3
        self.assertEqual(asus._parse_mouse(bytes(discrete), asus.DISCRETE), (75, ChargeStatus.Charging))

        carry = bytearray(packet)
        carry[7] = 2
        self.assertEqual(asus._parse_mouse(bytes(carry), asus.CARRY), (50, ChargeStatus.Charging))

    def test_asus_keyboard_packet(self):
        packet = bytearray(65)
        packet[1] = 0x12
        packet[2] = 0x01
        packet[6] = 88
        packet[9] = 0
        self.assertEqual(asus._parse_keyboard(packet, 6), (88, ChargeStatus.Discharging))
        packet[9] = 1
        self.assertEqual(asus._parse_keyboard(packet, 6), (88, ChargeStatus.Charging))

    def test_asus_poll_scripted(self):
        target = device(
            vid=0x0B05,
            pid=0x197F,
            path=r"\\?\hid#vid_0b05&pid_197f&mi_00#test",
            product="ROG Gladius III Wireless",
            input_len=65,
            output_len=65,
            container_id=None,
        )

        def script(dev, mode, data):
            if mode == "rw" and data[0] == 0x00 and data[1] == 0x12 and data[2] == 0x07:
                reply = bytearray(65)
                reply[1] = 0x12
                reply[2] = 0x07
                reply[5] = 74
                return bytes(reply)
            return None

        result = asus.poll([target], [], ScriptedTransport([target], script))
        self.assertEqual(len(result), 1)
        self.assertEqual(result[0].name, "ROG Gladius III Wireless")
        self.assertEqual(result[0].percent, 74)
        self.assertEqual(result[0].status, ChargeStatus.Discharging)

    def test_compx_packet_prefers_firmware_percent(self):
        packet = bytearray(17)
        packet[0] = compx.COMPX_REPORT_ID
        packet[1] = compx.COMPX_BATTERY_CMD
        packet[6] = 50
        packet[7] = 0
        packet[8] = 0x0F
        packet[9] = 0x0C
        packet[16] = compx._compx_checksum(packet[:16])
        self.assertEqual(compx.parse_compx_packet(bytes(packet)), (50, ChargeStatus.Discharging))

        packet[6] = 0
        packet[8] = 0x0F
        packet[9] = 0x0C
        packet[16] = compx._compx_checksum(packet[:16])
        self.assertEqual(compx.parse_compx_packet(bytes(packet)), (46, ChargeStatus.Discharging))

        packet[16] ^= 0xFF
        self.assertIsNone(compx.parse_compx_packet(bytes(packet)))

    def test_compx_aurora_and_aula_parsers(self):
        aurora = bytearray(65)
        aurora[1] = 0xA1
        aurora[4] = 0x02
        aurora[6] = 0x83
        aurora[7] = 0
        aurora[8] = 64
        self.assertEqual(compx.parse_aurora_packet(bytes(aurora)), (64, ChargeStatus.Discharging))

        aula = bytearray(20)
        aula[0] = 0x13
        aula[1] = 0x4A
        aula[5] = 77
        aula[6] = 0x01
        aula[19] = sum(aula[:19]) & 0xFF
        self.assertEqual(compx.parse_aula_f75_packet(bytes(aula)), (77, ChargeStatus.Discharging))

    def test_compx_poll_scripted(self):
        target = device(
            vid=0x3554,
            pid=0xFB50,
            path=r"\\?\hid#vid_3554&pid_fb50&mi_02#test",
            product="VGN F1 SE",
            usage_page=0xFF02,
            input_len=65,
            output_len=65,
            feature_len=0,
            container_id=None,
        )

        def script(dev, mode, data):
            if mode == "rw" and data[:17] == compx.COMPX_REQUEST:
                reply = bytearray(17)
                reply[0] = 0x08
                reply[1] = 0x04
                reply[6] = 50
                reply[7] = 0
                reply[8] = 0x0F
                reply[9] = 0x4C
                reply[16] = compx._compx_checksum(reply[:16])
                return bytes(reply)
            return None

        result = compx.poll([target], [], ScriptedTransport([target], script))
        self.assertEqual(len(result), 1)
        self.assertEqual(result[0].name, "VGN F1 SE")
        self.assertEqual(result[0].percent, 50)
        self.assertEqual(result[0].status, ChargeStatus.Discharging)

    def test_community_parsers(self):
        endgame = bytearray(65)
        endgame[0] = 0
        endgame[1] = 0xA1
        endgame[2] = 0x01
        endgame[17] = 72
        self.assertEqual(community.parse_endgame_gear_reply(bytes(endgame)), 72)

        final = bytearray(64)
        final[0:6] = bytes([0x05, 0x04, 0x05, 0x02])
        final[4:6] = (4196).to_bytes(2, "little")
        self.assertEqual(community.parse_finalmouse_voltage_reply(bytes(final)), 100)

        self.assertEqual(community.parse_yichip_3151_reply([0xF7, 0x01, 84, 0, 0, 0, 1]), (84, ChargeStatus.Charging))
        self.assertEqual(community.parse_keychron_mouse_reply([0xB4, 65, 0, 0]), (65, ChargeStatus.Discharging))
        self.assertEqual(community.parse_apple_magic_reply([0x90, 0, 77]), 77)
        self.assertEqual(community.parse_nuphy_reply([0x05, 0x01, 88, 1]), (88, ChargeStatus.Charging))
        self.assertEqual(community.parse_keychron_kb_reply([0xF7, 0x01, 61, 0, 0, 0, 0]), (61, ChargeStatus.Discharging))
        self.assertEqual(community.parse_ajazz_8k_reply([0x05, 0, 0, 100, 1, 1, 1, 2]), (100, ChargeStatus.Unknown))

    def test_community_endgame_poll_scripted(self):
        target = device(
            vid=0x3367,
            pid=0x1234,
            usage_page=0xFF01,
            usage=1,
            path=r"\\?\hid#vid_3367&pid_1234&mi_01#test",
            product="Endgame Gear Wireless Mouse",
            input_len=65,
            output_len=64,
            feature_len=65,
            container_id=None,
        )

        def script(dev, mode, data):
            if mode == "feature":
                reply = bytearray(65)
                reply[1] = 0xA1
                reply[2] = 0x01
                reply[17] = 72
                return bytes(reply)
            return None

        result = community.poll([target], [], ScriptedTransport([target], script))
        self.assertEqual(len(result), 1)
        self.assertEqual(result[0].percent, 72)
        self.assertEqual(result[0].status, ChargeStatus.Discharging)

    def test_hyperx_cloud2_and_flight_parsers(self):
        level = bytes([0x06, 0xFF, 0xBB, 0x02, 0, 0x0E, 0xF0, 78])
        charging = bytes([0x06, 0xFF, 0xBB, 0x03, 0x01])
        self.assertEqual(hyperx.parse_cloud2_level(level), 78)
        self.assertEqual(hyperx.parse_cloud2_charging(charging), True)
        self.assertEqual(hyperx.parse_cloud2_charging(bytes([0x06, 0xFF, 0xBB, 0x03, 0x00])), False)

        flight = bytearray(20)
        flight[0] = 0x21
        flight[3] = 0x0F
        flight[4] = 0x5A
        self.assertEqual(hyperx.parse_cloud_flight_packet(flight), (82, ChargeStatus.Discharging))

        flight[3] = 0x10
        flight[4] = 0x40
        self.assertEqual(hyperx.parse_cloud_flight_packet(flight), (99, ChargeStatus.Charging))

    def test_hyperx_cloud2_poll_scripted(self):
        target = device(
            vid=0x03F0,
            pid=0x0696,
            usage_page=0xFF90,
            usage=0x0303,
            path=r"\\?\hid#vid_03f0&pid_0696&mi_02#test",
            product="HyperX Cloud II Wireless",
            input_len=64,
            output_len=64,
            container_id=None,
        )

        def script(dev, mode, data):
            if mode == "rw" and data[0:4] == bytes([0x06, 0xFF, 0xBB, 0x02]):
                reply = bytearray(20)
                reply[0:8] = bytes([0x06, 0xFF, 0xBB, 0x02, 0, 0x0E, 0xF0, 78])
                return bytes(reply)
            if mode == "rw" and data[0:4] == bytes([0x06, 0xFF, 0xBB, 0x03]):
                reply = bytearray(20)
                reply[0:5] = bytes([0x06, 0xFF, 0xBB, 0x03, 0x00])
                return bytes(reply)
            return None

        result = hyperx.poll([target], [], ScriptedTransport([target], script))
        self.assertEqual(len(result), 1)
        self.assertEqual(result[0].percent, 78)
        self.assertEqual(result[0].status, ChargeStatus.Discharging)

    def test_steelseries_quantum(self):
        self.assertEqual(
            steelseries._parse_quantum(bytes([0x00, 0xD2, 15]), 0xD2),
            (70, ChargeStatus.Discharging),
        )
        self.assertEqual(
            steelseries._parse_quantum(bytes([0x00, 0x92, 0x80 | 17]), 0x92),
            (80, ChargeStatus.Charging),
        )

    def test_steelseries_nova5(self):
        packet = bytes([0, 0xB0, 3, 2, 99, 1]) + bytes(11)
        self.assertEqual(steelseries._nova5_status(packet), (99, ChargeStatus.Charging))

    def test_corsair_void(self):
        self.assertEqual(
            corsair.parse_void(bytes([0x64, 0x00, 0x80 | 68, 0xB1, 0x01])),
            (68, ChargeStatus.Discharging),
        )
        self.assertEqual(
            corsair.parse_bragi_reply(bytes([0x00, 0x09, 0x02, 0x00, 0xB6, 0x03, 0x00])),
            950,
        )

    def test_sony_decoding(self):
        self.assertEqual(sony.parse_dualsense(0x18), (85, ChargeStatus.Charging))
        self.assertEqual(sony.parse_ds4(0x1B), (100, ChargeStatus.Full))

    def test_logitech_hidpp_battery(self):
        fake = device(
            path="bt",
            vid=0x046D,
            pid=0xB012,
            product="MX Master 3",
            usage_page=0xFF00,
            output_len=20,
            input_len=20,
            container_id="logitech-test",
        )

        def script(target, mode, data):
            if mode != "rw":
                return None
            if data[2] == 0x00 and data[4:6] == bytes([0x10, 0x04]):
                reply = bytearray(20)
                reply[0] = 0x11
                reply[1] = 0xFF
                reply[2] = 0x00
                reply[3] = data[3]
                reply[4] = 8
                return bytes(reply)
            if data[2] == 8 and (data[3] & 0xF0) == 0x10:
                reply = bytearray(20)
                reply[0] = 0x11
                reply[1] = 0xFF
                reply[2] = 8
                reply[3] = data[3]
                reply[4] = 45
                reply[6] = 0
                return bytes(reply)
            return None

        devices = DevicePoller().poll_all(ScriptedTransport([fake], script))
        matches = [item for item in devices if item.name == "MX Master 3"]
        self.assertEqual(len(matches), 1)
        self.assertEqual(matches[0].percent, 45)
        self.assertEqual(matches[0].status, ChargeStatus.Discharging)
        self.assertEqual(matches[0].connection, ConnectionType.Bluetooth)

    def test_meetion_and_sonix_reports(self):
        self.assertEqual(
            meetion.parse_report(bytes([0xB5, 0x01, 0x01, 41, 0, 0, 0, 0])),
            41,
        )
        reply = bytearray(33)
        reply[:5] = bytes([0, 0x20, 1, 0, 54])
        self.assertEqual(sonix.parse_report(bytes(reply), False), 54)


class BattrayBluetoothTests(unittest.TestCase):
    def test_classify_bt_device(self):
        self.assertEqual(
            bluetooth.classify_bt_device("BTK10", (0x04 << 8) | (0x06 << 2), False),
            DeviceKind.Headset,
        )
        self.assertEqual(
            bluetooth.classify_bt_device("Generic", (0x05 << 8) | (0x20 << 2), False),
            DeviceKind.Mouse,
        )
        self.assertEqual(bluetooth.classify_bt_device("AirPods Pro", None, True), DeviceKind.Headset)
        self.assertEqual(
            bluetooth.classify_bt_device("Xbox Wireless Controller", None, False),
            DeviceKind.Gamepad,
        )
        self.assertEqual(bluetooth.classify_bt_device("JBL Tune 770NC", None, True), DeviceKind.Headset)
        self.assertEqual(bluetooth.classify_bt_device("JBL Flip 6", None, True), DeviceKind.Speaker)
        self.assertEqual(bluetooth.classify_bt_device("WF-1000XM5", None, True), DeviceKind.Headset)
        self.assertEqual(
            bluetooth.classify_bt_device("Nothing Ear (2)", None, True), DeviceKind.Headset
        )
        self.assertEqual(bluetooth.classify_bt_device("MCHOSE A7 Ultra", None, False), DeviceKind.Mouse)
        self.assertEqual(bluetooth.classify_bt_device("AULA F75", None, False), DeviceKind.Keyboard)

    def test_is_noise_name(self):
        self.assertTrue(bluetooth.is_noise_name("Generic Attribute"))
        self.assertTrue(bluetooth.is_noise_name("RFCOMM"))
        self.assertTrue(bluetooth.is_noise_name("A2DP"))
        self.assertFalse(bluetooth.is_noise_name("Sony WH-1000XM5"))


class BattrayGalaxyBudsTests(unittest.TestCase):
    def test_parse_frames_uses_lower_reachable_earbud(self):
        payload = bytes([0x60, 0, 68, 60, 0, 0, 0, 79])
        frame = bytearray([0xFD, 10, 0])
        frame.extend(payload)
        frame.extend(galaxy_buds.crc(payload).to_bytes(2, "little"))
        frame.append(0xDD)
        parsed = galaxy_buds.parse_frames(bytes(frame), legacy=False)
        self.assertIsNotNone(parsed)
        assert parsed is not None
        self.assertEqual(parsed.lowest_earbud(), (60, False))
        self.assertEqual(parsed.case, (79, False))
        self.assertIsNone(galaxy_buds.parse_frames(bytes(frame), legacy=True))
        self.assertIsNone(galaxy_buds.parse_frames(bytes(frame[:-1]), legacy=False))
        corrupted = bytearray(frame)
        corrupted[6] = 1
        self.assertIsNone(galaxy_buds.parse_frames(bytes(corrupted), legacy=False))


class BattrayNothingEarTests(unittest.TestCase):
    def test_parse_frames_crc_and_case(self):
        reply = bytearray(
            [0x55, 0x60, 1, 7, 0xC0, 7, 0, 1, 3, 2, 66, 3, 0x80 | 58, 4, 10]
        )
        reply.extend(nothing_ear.crc(bytes(reply)).to_bytes(2, "little"))
        parsed = nothing_ear.parse_frames(bytes(reply))
        self.assertIsNotNone(parsed)
        assert parsed is not None
        percent, status, parts = parsed
        self.assertEqual(percent, 58)
        self.assertEqual(status, ChargeStatus.Charging)
        self.assertEqual(
            parts,
            BatteryParts(left=(66, False), right=(58, True), case=(10, False)),
        )
        self.assertIsNone(nothing_ear.parse_frames(bytes(reply[:-2])))
        corrupted = bytearray(reply)
        corrupted[11] = 4
        self.assertIsNone(nothing_ear.parse_frames(bytes(corrupted)))


class BattraySonyHeadphonesTests(unittest.TestCase):
    def test_checksum_and_frame_round_trip(self):
        frame = sony_headphones.encode(0x0C, 1, bytes([0x23, 8, 0x3C, 1]))
        self.assertEqual(frame[0], 0x3E)
        self.assertEqual(frame[-1], 0x3C)
        decoded = sony_headphones.decode(frame[1:-1])
        self.assertIsNotNone(decoded)
        assert decoded is not None
        kind, sequence, payload = decoded
        self.assertEqual(kind, 0x0C)
        self.assertEqual(sequence, 1)
        self.assertEqual(payload, bytes([0x23, 8, 0x3C, 1]))

    def test_take_frame_resynchronizes(self):
        frame = sony_headphones.encode(0x0C, 1, bytes([0x23, 8, 0x3C, 1]))
        stream = bytearray([1, 0x3E, 0x12])
        stream.extend(frame[:-1])
        self.assertIsNone(sony_headphones.take_frame(stream))
        stream.append(0x3C)
        decoded = sony_headphones.take_frame(stream)
        self.assertIsNotNone(decoded)
        assert decoded is not None
        kind, sequence, payload = decoded
        self.assertEqual(kind, 0x0C)
        self.assertEqual(sequence, 1)
        parsed = sony_headphones.parse_battery(payload)
        self.assertIsNotNone(parsed)
        assert parsed is not None
        self.assertEqual(parsed[0], 60)
        self.assertEqual(parsed[1], ChargeStatus.Charging)
        self.assertIsNone(parsed[2])

    def test_parse_battery_earbuds(self):
        parsed = sony_headphones.parse_battery(bytes([0x23, 9, 0, 0, 43, 1]))
        self.assertIsNotNone(parsed)
        assert parsed is not None
        percent, status, parts = parsed
        self.assertEqual(percent, 43)
        self.assertEqual(status, ChargeStatus.Charging)
        self.assertEqual(parts.left, None)
        self.assertEqual(parts.right, (43, True))
        self.assertEqual(parts.case, None)

    def test_supported_types(self):
        self.assertEqual(
            sony_headphones.supported_types(bytes([7, 0, 3, 0x28, 0, 0x29, 1, 0x2A, 0])),
            [9, 8],
        )


class BattrayWakeEventsTests(unittest.TestCase):
    def _entry(self, vid, pid, usage_page, usage, input_len, output_len=8):
        return HidDevice(
            path=r"\\?\hid#test#test",
            vid=vid,
            pid=pid,
            usage_page=usage_page,
            usage=usage,
            input_len=input_len,
            output_len=output_len,
            feature_len=0,
            product="Test",
            container_id=None,
        )

    def test_raigor_supported(self):
        entry = self._entry(0x1EA7, 0x66, 0xFFB5, 1, 8, 8)
        self.assertTrue(wake_events.supported(entry))
        entry = self._entry(0x1EA7, 0x66, 0xFFB5, 1, 8, 7)
        self.assertFalse(wake_events.supported(entry))

    def test_meetion_supported(self):
        entry = self._entry(0x24AE, 0x1414, 0xFF00, 2, 13, 13)
        self.assertTrue(wake_events.supported(entry))
        entry = self._entry(0x24AE, 0x1417, 0xFF00, 2, 16, 16)
        self.assertTrue(wake_events.supported(entry))
        entry = self._entry(0x24AE, 0x1414, 0xFF00, 2, 13, 12)
        self.assertFalse(wake_events.supported(entry))

    def test_status_event(self):
        raigor = self._entry(0x1EA7, 0x66, 0xFFB5, 1, 8, 8)
        self.assertEqual(
            wake_events.status_event(raigor, bytes([0xB5, 0x67, 0, 0, 0, 0, 8, 45])),
            (8, 45),
        )
        self.assertIsNone(
            wake_events.status_event(raigor, bytes([0xB5, 0x05, 0x94, 4, 0, 0, 45, 0]))
        )
        meetion = self._entry(0x24AE, 0x1414, 0xFF00, 2, 13, 13)
        self.assertEqual(
            wake_events.status_event(
                meetion,
                bytes([7, 0, 0, 0, 0, 0, 0, 1, 54]) + bytes(4),
            ),
            (1, 54),
        )


class BattrayRfcommTests(unittest.TestCase):
    def test_paused_hid_compat(self):
        from pyrodock.battray.model import physical_id_hash

        blocked = set()
        self.assertFalse(rfcomm.paused_hid_compat(blocked, "container-a"))
        digest = f"{physical_id_hash('container-a'):016x}"
        blocked.add(f"hid:{digest}")
        self.assertTrue(rfcomm.paused_hid_compat(blocked, "container-a"))
        self.assertFalse(rfcomm.paused_hid_compat(blocked, "container-b"))
        blocked.add("container-b")
        self.assertTrue(rfcomm.paused_hid_compat(blocked, "container-b"))


class BattrayPollerTests(unittest.TestCase):
    def test_steelseries_device_is_found(self):
        fake = device(
            path="mi_03",
            vid=0x1038,
            pid=0x1838,
            product="SteelSeries Aerox 3 Wireless",
            container_id="steel-series-test",
        )

        def script(target, mode, data):
            if mode == "rw" and data[:2] == bytes([0x00, 0xD2]):
                return bytes([0x00, 0xD2, 15])
            return None

        devices = DevicePoller().poll_all(ScriptedTransport([fake], script))
        matches = [item for item in devices if item.name == "SteelSeries Aerox 3 Wireless"]
        self.assertEqual(len(matches), 1)
        self.assertEqual(matches[0].percent, 70)
        self.assertEqual(matches[0].status, ChargeStatus.Discharging)


class PluginTests(unittest.TestCase):
    def test_plugin_updates_tile_and_list(self):
        app = QApplication.instance() or QApplication([])
        self.assertIsInstance(app, QApplication)
        plugin = DevicesPlugin.__new__(DevicesPlugin)
        from PySide6.QtCore import QObject

        QObject.__init__(plugin)
        tile = Tile("activity")
        tile.title("Devices").subtitle("Scanning...")
        plugin._tile = tile
        plugin._list = DeviceList()
        plugin._devices = []
        plugin._apply_devices(
            [
                DeviceBattery.create(
                    "hid:test",
                    "Test Mouse",
                    DeviceKind.Mouse,
                    ConnectionType.Usb,
                    12,
                    ChargeStatus.Discharging,
                )
            ]
        )
        subtitle = tile.findChild(QLabel, "TileSubtitle")
        self.assertIsNotNone(subtitle)
        assert subtitle is not None
        self.assertEqual(subtitle.text(), "1 device · lowest 12%")
        self.assertEqual(plugin._list.layout.count(), 1)


if __name__ == "__main__":
    unittest.main()