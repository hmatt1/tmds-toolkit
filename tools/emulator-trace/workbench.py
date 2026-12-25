"""Starts a private copy of the melonDS workbench and talks to its API. Windows, standard library only.

Written from the API's protocol (JSON-RPC 2.0, one object per line, TCP on 127.0.0.1); it shares no code with melonDS.

The emulator never touches the owner's files: the exe and the ROM are copied to a folder of their own, and the portable
build keeps its settings, API token and save file there. It always runs on a hidden Windows desktop of its own: nothing shows
on the owner's desktop or taskbar and it can never take the focus. It gets no sound device and no game controller, and runs at
below-normal priority. It belongs to a job object that ends it when this process ends, however it ends.
"""
import ctypes
import json
import os
import shutil
import socket
import time
from ctypes import wintypes

SETTINGS = """LimitFPS = false
AudioSync = false
PauseLostFocus = false

[JIT]
Enable = false

[Mic]
InputType = 0

[Instance0.RTC]
SyncToHost = false

[Instance0.Audio]
Volume = 0
"""


# read by SDL, the library melonDS uses for sound and controllers: a silent stand-in for the sound card, and hands off the
# controllers, which a game the owner is playing may be using
SDL_SETTINGS = {
    "SDL_AUDIODRIVER": "dummy", "SDL_XINPUT_ENABLED": "0", "SDL_DIRECTINPUT_ENABLED": "0", "SDL_JOYSTICK_HIDAPI": "0",
    "SDL_JOYSTICK_RAWINPUT": "0", "SDL_JOYSTICK_WGI": "0",
}


# Seconds to wait for the emulator to start and to answer. Long, because Windows lets every program that draws wait while another
# one keeps the graphics card busy: up to 110 seconds were measured. An emulator that ended is noticed at once
PATIENCE = 300


class WorkbenchError(Exception):
    pass


# ---------------------------------------------------------------- the process

class _StartupInfo(ctypes.Structure):
    _fields_ = [("cb", wintypes.DWORD), ("lpReserved", wintypes.LPWSTR), ("lpDesktop", wintypes.LPWSTR),
                ("lpTitle", wintypes.LPWSTR), ("dwX", wintypes.DWORD), ("dwY", wintypes.DWORD),
                ("dwXSize", wintypes.DWORD), ("dwYSize", wintypes.DWORD), ("dwXCountChars", wintypes.DWORD),
                ("dwYCountChars", wintypes.DWORD), ("dwFillAttribute", wintypes.DWORD), ("dwFlags", wintypes.DWORD),
                ("wShowWindow", wintypes.WORD), ("cbReserved2", wintypes.WORD), ("lpReserved2", ctypes.c_void_p),
                ("hStdInput", wintypes.HANDLE), ("hStdOutput", wintypes.HANDLE), ("hStdError", wintypes.HANDLE)]


class _ProcessInfo(ctypes.Structure):
    _fields_ = [("hProcess", wintypes.HANDLE), ("hThread", wintypes.HANDLE),
                ("dwProcessId", wintypes.DWORD), ("dwThreadId", wintypes.DWORD)]


class _JobLimits(ctypes.Structure):
    # JOBOBJECT_EXTENDED_LIMIT_INFORMATION
    _fields_ = [("PerProcessUserTimeLimit", ctypes.c_int64), ("PerJobUserTimeLimit", ctypes.c_int64),
                ("LimitFlags", wintypes.DWORD), ("MinimumWorkingSetSize", ctypes.c_size_t),
                ("MaximumWorkingSetSize", ctypes.c_size_t), ("ActiveProcessLimit", wintypes.DWORD),
                ("Affinity", ctypes.c_size_t), ("PriorityClass", wintypes.DWORD), ("SchedulingClass", wintypes.DWORD),
                ("IoInfo", ctypes.c_uint64 * 6), ("ProcessMemoryLimit", ctypes.c_size_t),
                ("JobMemoryLimit", ctypes.c_size_t), ("PeakProcessMemoryUsed", ctypes.c_size_t),
                ("PeakJobMemoryUsed", ctypes.c_size_t)]


_CREATE_SUSPENDED = 0x4
_BELOW_NORMAL_PRIORITY_CLASS = 0x4000
_JOB_LIMIT_KILL_ON_CLOSE = 0x2000
_JOB_EXTENDED_LIMITS = 9
_GENERIC_ALL = 0x10000000
_CREATE_UNICODE_ENVIRONMENT = 0x400


def _api(dll, name, restype, *argtypes):
    f = getattr(ctypes.WinDLL(dll, use_last_error=True), name)
    f.restype, f.argtypes = restype, argtypes
    return f


class _Process:
    """A process in a job of its own, on a hidden desktop of its own."""

    def __init__(self, exe, args, cwd):
        void, handle, dword, boolean = ctypes.c_void_p, wintypes.HANDLE, wintypes.DWORD, wintypes.BOOL
        self._close = _api("kernel32", "CloseHandle", boolean, handle)
        self._wait = _api("kernel32", "WaitForSingleObject", dword, handle, dword)
        self._terminate = _api("kernel32", "TerminateJobObject", boolean, handle, wintypes.UINT)
        self._close_desktop = _api("user32", "CloseDesktop", boolean, handle)
        create_job = _api("kernel32", "CreateJobObjectW", handle, void, wintypes.LPCWSTR)
        set_job = _api("kernel32", "SetInformationJobObject", boolean, handle, ctypes.c_int, void, dword)
        assign = _api("kernel32", "AssignProcessToJobObject", boolean, handle, handle)
        create = _api("kernel32", "CreateProcessW", boolean, wintypes.LPCWSTR, wintypes.LPWSTR, void, void, boolean, dword,
                      void, wintypes.LPCWSTR, ctypes.POINTER(_StartupInfo), ctypes.POINTER(_ProcessInfo))
        resume = _api("kernel32", "ResumeThread", dword, handle)
        create_desktop = _api("user32", "CreateDesktopW", handle, wintypes.LPCWSTR, void, void, dword, dword, void)

        self.handle = self._job = self._desktop = None
        start = _StartupInfo()
        start.cb = ctypes.sizeof(start)
        name = "tmds-trace-%d-%s" % (os.getpid(), os.urandom(8).hex())     # not the clock: it stands still for up to 16 ms
        self._desktop = create_desktop(name, None, None, 0, _GENERIC_ALL, None)
        if not self._desktop:
            raise ctypes.WinError(ctypes.get_last_error())
        start.lpDesktop = "winsta0\\" + name
        # whatever looks for the user's own settings finds an empty folder that goes away with the emulator
        home = os.path.join(cwd, "home")
        os.makedirs(home)
        environment = {k: v for k, v in os.environ.items() if k.upper() not in ("APPDATA", "LOCALAPPDATA", "USERPROFILE")}
        environment.update(SDL_SETTINGS, APPDATA=home, LOCALAPPDATA=home, USERPROFILE=home)
        block = ctypes.create_unicode_buffer("".join("%s=%s\0" % i for i in sorted(environment.items(), key=lambda i: i[0].upper())))
        info = _ProcessInfo()
        try:
            self._job = create_job(None, None)
            limits = _JobLimits()
            limits.LimitFlags = _JOB_LIMIT_KILL_ON_CLOSE
            if not self._job or not set_job(self._job, _JOB_EXTENDED_LIMITS, ctypes.byref(limits), ctypes.sizeof(limits)):
                raise ctypes.WinError(ctypes.get_last_error())
            line = ctypes.create_unicode_buffer(" ".join('"%s"' % a for a in [exe] + args))
            # suspended until it is in the job: it can't outlive us from its first instruction on
            if not create(exe, line, None, None, False, _CREATE_SUSPENDED | _BELOW_NORMAL_PRIORITY_CLASS | _CREATE_UNICODE_ENVIRONMENT,
                          block, cwd, ctypes.byref(start), ctypes.byref(info)):
                raise ctypes.WinError(ctypes.get_last_error())
            self.handle, self.pid = info.hProcess, info.dwProcessId
            if not assign(self._job, self.handle):
                error = ctypes.WinError(ctypes.get_last_error())
                _api("kernel32", "TerminateProcess", boolean, handle, wintypes.UINT)(self.handle, 1)
                raise error
            resume(info.hThread)
        except BaseException:
            self.kill()
            raise
        finally:
            if info.hThread:
                self._close(info.hThread)

    def running(self):
        return self.handle is not None and self._wait(self.handle, 0) != 0

    def stop(self):
        """Ends the emulator from another thread. Whoever waits for its answer is told, and closes it as ever."""
        if self._job:
            self._terminate(self._job, 1)

    def kill(self):
        if self._job:
            self._terminate(self._job, 1)
        if self.handle:
            self._wait(self.handle, 10000)
            self._close(self.handle)
        if self._job:
            self._close(self._job)
        if self._desktop:
            self._close_desktop(self._desktop)
        self.handle = self._job = self._desktop = None


# ---------------------------------------------------------------- the API

class Connection:
    """The control endpoint, which answers read calls too."""

    def __init__(self, port, token, timeout=PATIENCE):
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=timeout)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.buffer = b""
        self.next_id = 1
        self.events = []        # events read while waiting for a reply
        self.replies = {}       # replies read while waiting for something else
        self.call("auth", token=token, agent="tmds-trace")

    def close(self):
        self.sock.close()

    def _encode(self, method, params, with_id=True):
        message = {"jsonrpc": "2.0", "method": method, "params": params}
        if with_id:
            message["id"] = self.next_id
            self.next_id += 1
        return message.get("id"), json.dumps(message, separators=(",", ":")).encode() + b"\n"

    def notify(self, method, **params):
        """Sends a call that gets no reply."""
        self.sock.sendall(self._encode(method, params, False)[1])

    def send(self, calls):
        """Sends [(method, params)] in one packet and returns their ids."""
        encoded = [self._encode(m, p) for m, p in calls]
        self.sock.sendall(b"".join(e[1] for e in encoded))
        return [e[0] for e in encoded]

    def _read_message(self):
        while b"\n" not in self.buffer:
            data = self.sock.recv(1 << 20)
            if not data:
                raise WorkbenchError("the emulator closed the connection")
            self.buffer += data
        line, self.buffer = self.buffer.split(b"\n", 1)
        message = json.loads(line)
        if "method" in message:
            self.events.append((message["method"].removeprefix("event."), message["params"]))
        else:
            self.replies[message["id"]] = message

    def result(self, call_id):
        while call_id not in self.replies:
            self._read_message()
        message = self.replies.pop(call_id)
        if "error" in message:
            raise WorkbenchError(message["error"]["message"])
        return message["result"]

    def calls(self, calls):
        return [self.result(i) for i in self.send(calls)]

    def call(self, method, **params):
        return self.calls([(method, params)])[0]

    def wait(self, call_id, event):
        """The next `event`'s parameters, or None once the reply to `call_id` is here and no such event came before it."""
        while True:
            while self.events:
                name, params = self.events.pop(0)
                if name == event:
                    return params
            if call_id in self.replies:
                return None
            self._read_message()


class Workbench:
    """One running emulator with its connection. Use it in a `with`: leaving it always ends the emulator."""

    def __init__(self, exe, rom, folder, port=47960, memory_write=False):
        if not 1024 <= port < 65535:
            raise WorkbenchError("the port must be between 1024 and 65534")
        for p in (port, port + 1):
            with socket.socket() as s:
                s.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
                try:
                    s.bind(("127.0.0.1", p))
                except OSError:
                    raise WorkbenchError("port %d is in use: give another one" % p) from None
        folder = os.path.abspath(folder)
        if os.path.exists(folder):
            raise WorkbenchError("%s exists already: every emulator needs a new folder" % folder)
        os.makedirs(os.path.join(folder, "rom"))
        os.makedirs(os.path.join(folder, "kb"))
        self.folder = folder
        self.rom = os.path.join(folder, "rom", "tm.nds")
        own_exe = os.path.join(folder, "melonDS.exe")
        shutil.copyfile(exe, own_exe)
        shutil.copyfile(rom, self.rom)
        with open(os.path.join(folder, "melonDS.toml"), "w", encoding="utf-8", newline="\n") as f:
            f.write(SETTINGS)
        args = ["--api", "--api-port", str(port), "--no-record", "--kb", os.path.join(folder, "kb", "knowledge.db")]
        if memory_write:
            args.append("--api-memory-write")
        self.connection = None
        self.process = _Process(own_exe, args, folder)
        try:
            info = self._read_info(os.path.join(folder, "workbench", "api.json"))
            self.connection = Connection(info["control_port"], info["token"])
        except BaseException:
            self.close()
            raise

    def _read_info(self, path):
        end = time.monotonic() + PATIENCE
        while time.monotonic() < end:
            if not self.process.running():
                raise WorkbenchError("the emulator ended while starting")
            try:
                with open(path, encoding="utf-8") as f:
                    info = json.load(f)
                if info["pid"] != self.process.pid:
                    raise WorkbenchError("api.json belongs to process %d, not to ours (%d)" % (info["pid"], self.process.pid))
                return info
            except (FileNotFoundError, json.JSONDecodeError):
                time.sleep(0.05)
        raise WorkbenchError("the emulator did not open its API within %d seconds" % PATIENCE)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def close(self):
        if self.connection:
            self.connection.close()
            self.connection = None
        self.process.kill()

    # ------------------------------------------------------------ calls used by the tools

    def call(self, method, **params):
        return self.connection.call(method, **params)

    def read(self, addr, size):
        return bytes.fromhex(self.call("memory.read", addr=addr, size=size)["hex"])

    def word(self, addr):
        return int.from_bytes(self.read(addr, 4), "little")

    def wait_paused(self):
        """Pauses if needed and returns the status once the emulation thread itself says it is paused."""
        end = time.monotonic() + PATIENCE
        while time.monotonic() < end:
            status = self.call("status.get")
            if status["state"] == "paused":
                return status
            if status["state"] == "running":
                self.call("execution.control", action="pause")
        raise WorkbenchError("the emulator did not pause")

    def hold(self, buttons, frames):
        """Holds buttons for a number of frames, from pause to pause."""
        self.wait_paused()
        reply = self.call("input.send", buttons=buttons, frames=frames, capture=False)
        if reply["overridden"] or reply["interrupted"]:
            raise WorkbenchError("somebody pressed a button or paused the emulator: %r" % reply)
        return self.wait_paused()
