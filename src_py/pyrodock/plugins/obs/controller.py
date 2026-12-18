from __future__ import annotations

import asyncio
import threading


class AsyncRunner:
    def __init__(self) -> None:
        self._loop = asyncio.new_event_loop()
        self._thread = threading.Thread(
            target=self._run,
            daemon=True,
            name="obs-async",
        )
        self._thread.start()

    def _run(self) -> None:
        asyncio.set_event_loop(self._loop)
        self._loop.run_forever()

    def _stop(self) -> None:
        tasks = asyncio.all_tasks(self._loop)
        if not tasks:
            self._loop.stop()
            return
        for task in tasks:
            task.cancel()

        async def _wait_for_tasks() -> None:
            await asyncio.gather(*tasks, return_exceptions=True)
            self._loop.stop()

        self._loop.create_task(_wait_for_tasks())

    def submit(self, coro):
        return asyncio.run_coroutine_threadsafe(coro, self._loop)

    def close(self) -> None:
        self._loop.call_soon_threadsafe(self._stop)
        self._thread.join(timeout=2)
        if self._thread.is_alive():
            raise RuntimeError("OBS event loop did not stop within 2 seconds")
        self._loop.close()


class ObsController:
    def __init__(self, host: str, port: int, password: str):
        self.host = host
        self.port = port
        self.password = password
        self._ws = None

    def update_connection_settings(self, host: str, port: int, password: str) -> None:
        self.host = host
        self.port = port
        self.password = password
        self._ws = None

    @property
    def connected(self) -> bool:
        return self._ws is not None and self._ws.is_identified()

    async def ensure_connected(self) -> None:
        if self.connected:
            return
        import simpleobsws
        ws = simpleobsws.WebSocketClient(
            url=f"ws://{self.host}:{self.port}",
            password=self.password or "",
        )
        await ws.connect()
        await ws.wait_until_identified()
        self._ws = ws

    async def get_state(self) -> dict:
        try:
            await self.ensure_connected()
        except Exception as e:
            self._ws = None
            return {"connected": False, "error": str(e)}
        try:
            import simpleobsws
            rec = await self._ws.call(simpleobsws.Request("GetRecordStatus"))
            stream = await self._ws.call(simpleobsws.Request("GetStreamStatus"))
            scene = await self._ws.call(simpleobsws.Request("GetCurrentProgramScene"))
            muted = None
            try:
                name = await self._mic_name()
                if name:
                    mr = await self._ws.call(
                        simpleobsws.Request("GetInputMute", {"inputName": name})
                    )
                    muted = bool(mr.responseData.get("inputMuted", False))
            except Exception:
                muted = None
            return {
                "muted": muted,
                "connected": True,
                "recording": bool(rec.responseData.get("outputActive", False)),
                "paused": bool(rec.responseData.get("outputPaused", False)),
                "streaming": bool(stream.responseData.get("outputActive", False)),
                "scene": scene.responseData.get("currentProgramSceneName", "") or "",
            }
        except Exception as e:
            self._ws = None
            return {"connected": False, "error": str(e)}

    async def _mic_name(self) -> str:
        import simpleobsws
        res = await self._ws.call(simpleobsws.Request("GetSpecialInputs"))
        data = res.responseData or {}
        for key in ("mic1", "mic2", "mic3", "mic4"):
            if data.get(key):
                return data[key]
        return ""

    async def toggle_mute(self) -> None:
        import simpleobsws
        await self.ensure_connected()
        name = await self._mic_name()
        if not name:
            raise RuntimeError("no microphone input configured in OBS")
        await self._ws.call(
            simpleobsws.Request("ToggleInputMute", {"inputName": name})
        )

    async def toggle_record(self) -> None:
        import simpleobsws
        await self.ensure_connected()
        rec = await self._ws.call(simpleobsws.Request("GetRecordStatus"))
        active = bool(rec.responseData.get("outputActive", False))
        await self._ws.call(
            simpleobsws.Request("StopRecord" if active else "StartRecord")
        )

    async def toggle_record_pause(self) -> None:
        import simpleobsws
        await self.ensure_connected()
        await self._ws.call(simpleobsws.Request("ToggleRecordPause"))

    async def toggle_stream(self) -> None:
        import simpleobsws
        await self.ensure_connected()
        st = await self._ws.call(simpleobsws.Request("GetStreamStatus"))
        active = bool(st.responseData.get("outputActive", False))
        await self._ws.call(
            simpleobsws.Request("StopStream" if active else "StartStream")
        )

    @staticmethod
    def launch_obs() -> tuple[bool, str]:
        import os
        import subprocess
        from pathlib import Path

        candidates = [
            Path(os.environ.get("ProgramFiles", r"C:\Program Files")) / "obs-studio" / "bin" / "64bit" / "obs64.exe",
            Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)")) / "obs-studio" / "bin" / "64bit" / "obs64.exe",
            Path(os.environ.get("LOCALAPPDATA", "")) / "Programs" / "obs-studio" / "bin" / "64bit" / "obs64.exe",
        ]
        for exe in candidates:
            if exe.is_file():
                try:
                    subprocess.Popen([str(exe)], cwd=str(exe.parent))
                    return True, "Launching OBS..."
                except Exception as exc:
                    return False, f"Launch failed: {exc}"
        return False, "obs64.exe not found"
