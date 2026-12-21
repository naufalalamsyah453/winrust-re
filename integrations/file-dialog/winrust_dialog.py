"""WinRust REfork dialog adapter for Windows Python applications."""
import os
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path, PureWindowsPath
from dataclasses import dataclass

@dataclass(frozen=True)
class Selection:
    paths: tuple
    filter_index: int

def _request(mode, title, directory, name, extension, index, filters):
    if mode not in ("open", "multiple", "save", "folder"):
        raise ValueError("Invalid dialog mode")
    fields = [mode, title, str(directory or ""), name, extension, str(index)]
    for label, pattern in filters:
        fields.extend((label, pattern))
    if any(not isinstance(f, str) or any(ord(c) < 32 for c in f) for f in fields):
        raise ValueError("Invalid dialog field")
    data = ("\n".join(fields) + "\n").encode("utf-8")
    if len(data) > 65536:
        raise ValueError("Request too long")
    return data

def _result(data, mode, count):
    if data == b"CANCEL\n":
        return None
    header, *paths = data.decode("utf-8").removesuffix("\n").split("\n")
    status, index, size = header.split()
    if (status != "OK" or not 1 <= int(index) <= max(1, count)
            or not 1 <= len(paths) == int(size) <= (64 if mode == "multiple" else 1)
            or not data.endswith(b"\n")):
        raise ValueError("Invalid broker response")
    for text in paths:
        path = PureWindowsPath(text)
        if (not path.is_absolute() or len(path.drive) != 2 or ".." in path.parts
                or any(ord(c) < 32 for c in text)):
            raise ValueError("Invalid broker path")
    return Selection(tuple(paths), int(index))

def choose(mode="open", *, title="Choose", directory=None, name="", extension="",
           index=1, filters=(), executable=None, parent=None):
    """Pass a Tk toplevel for application modality. None means user cancellation."""
    exe = Path(executable) if executable else Path(os.environ["ProgramFiles"]) / "rust-settings" / "winrust-dialog-compat.exe"
    if not exe.is_absolute():
        raise ValueError("Expected an absolute broker path")
    filters = tuple(filters)
    data = _request(mode, title, directory, name, extension, index, filters)
    def invoke():
        result = subprocess.run([str(exe), "--broker-v1"], input=data, capture_output=True,
                                check=True, creationflags=subprocess.CREATE_NO_WINDOW)
        return _result(result.stdout, mode, len(filters))
    if parent is None:
        return invoke()
    # Keep Tk dispatching paint, timers and accessibility events during the modal wait.
    import tkinter as tk
    done = tk.BooleanVar(master=parent)
    disabled = parent.attributes("-disabled")
    pool = ThreadPoolExecutor(max_workers=1)
    try:
        parent.attributes("-disabled", True)
        future = pool.submit(invoke)
        def poll():
            if future.done():
                done.set(True)
            else:
                parent.after(25, poll)
        parent.after(0, poll)
        parent.wait_variable(done)
        return future.result()
    finally:
        pool.shutdown(wait=False)
        if parent.winfo_exists():
            parent.attributes("-disabled", disabled)
            if not disabled:
                parent.lift()
