"""Opt-in Tkinter Open, Save As and Directory integration for a single application."""
from contextlib import contextmanager
from pathlib import Path, PureWindowsPath
import os
import re
import winrust_dialog

def _options(mode, options):
    opts = dict(options)
    parent = opts.pop("parent", None)
    if mode == "open" and opts.pop("multiple", False):
        mode = "multiple"
    if mode == "folder":
        if not opts.pop("mustexist", True):
            return None
    if mode == "save" and not opts.pop("confirmoverwrite", True):
        return None
    directory = opts.pop("initialdir", None)
    if directory and (len(PureWindowsPath(directory).drive) != 2 or not PureWindowsPath(directory).is_absolute()):
        return None
    groups = []
    for entry in opts.pop("filetypes", ()):
        if len(entry) not in (2, 3):
            return None
        label, patterns = entry[:2]  # optional third field is a Mac type code
        if isinstance(patterns, str):
            patterns = patterns.split()
        masks = ["*" + p if p.startswith(".") else p for p in patterns]
        if not masks or len(masks) > 32 or len(label.encode()) > 128:
            return None
        if masks not in (["*"], ["*.*"]) and any(not re.fullmatch(r"\*\.[a-zA-Z0-9_-]{1,24}", p) for p in masks):
            return None
        groups.append((label, ";".join(masks)))
    title = opts.pop("title", None) or {"save":"Save as", "folder":"Choose folder"}.get(mode, "Open")
    name = opts.pop("initialfile", "") or ""
    ext = (opts.pop("defaultextension", "") or "").lstrip(".")
    if mode != "save":
        if mode == "folder" and name:
            return None
        ext = ""
    if opts or len(groups) > 16 or (ext and not re.fullmatch("[a-zA-Z0-9_-]{1,24}", ext)):
        return None
    return dict(parent=parent, mode=mode, title=title, directory=directory, name=name, extension=ext, filters=groups)

@contextmanager
def enabled(executable=None, accept=None):
    """Scope to one Tk main loop. Optional accept(selection) may veto results."""
    from tkinter import filedialog
    exe = Path(executable) if executable else Path(os.environ["ProgramFiles"]) / "rust-settings" / "winrust-dialog-compat.exe"
    originals = {}
    def wrap(mode, original):
        def show(dialog, **options):
            merged = dict(dialog.options, **options)
            try:
                request = _options(mode, merged)
            except (ValueError, TypeError, AttributeError):
                request = None
            if request is None or not exe.is_file():
                return original(dialog, **options)
            owner = request["parent"] or getattr(dialog, "master", None)
            if owner is not None:
                request["parent"] = owner.winfo_toplevel()
            selection = winrust_dialog.choose(executable=exe, **request)
            multi = request["mode"] == "multiple"
            if selection is None or (accept is not None and not accept(selection)):
                return () if multi else ""
            first = Path(selection.paths[0])
            dialog.options["initialdir"] = str(first if mode == "folder" else first.parent)
            if mode == "save":
                dialog.options["initialfile"] = first.name
            dialog.filename = selection.paths if multi else selection.paths[0]
            return dialog.filename
        return show
    try:
        for cls, mode in ((filedialog.Open, "open"), (filedialog.SaveAs, "save"), (filedialog.Directory, "folder")):
            originals[cls] = cls.__dict__.get("show")
            cls.show = wrap(mode, cls.show)
        yield
    finally:
        for cls, method in originals.items():
            if method is None:
                del cls.show
            else:
                cls.show = method

if __name__ == "__main__":
    from idlelib.pyshell import main
    with enabled():
        main()
