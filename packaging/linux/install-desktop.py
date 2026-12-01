#!/usr/bin/env python3
"""Register a built Nodus binary with the current user's Linux desktop."""

import argparse
import os
import shutil
import subprocess
from pathlib import Path


APP_ID = "dev.saleem.nodus"
ICON = Path(__file__).resolve().parents[2] / "build/icon.svg"


def desktop_exec(path):
    # Exec arguments are quoted first, then escaped as desktop entry strings.
    escaped = "".join("\\" + ch if ch in '\\"$`' else ch for ch in str(path))
    return '"' + escaped.replace("\\", "\\\\").replace("%", "%%") + '"'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="path to the Nodus executable")
    binary = parser.parse_args().binary.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        parser.error(f"expected an executable file at {binary}")
    if "\n" in str(binary) or "\r" in str(binary):
        parser.error("the executable path must fit on one line")

    data = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")
    icons = data / "icons/hicolor"
    icon = icons / "scalable/apps" / f"{APP_ID}.svg"
    icon.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(ICON, icon)
    os.utime(icons, None)
    if (icons / "icon-theme.cache").exists() and shutil.which("gtk-update-icon-cache"):
        subprocess.run(["gtk-update-icon-cache", "-q", "-t", "-f", icons], check=True)

    entry = data / "applications" / f"{APP_ID}.desktop"
    entry.parent.mkdir(parents=True, exist_ok=True)
    template = Path(__file__).with_name(entry.name).read_text(encoding="utf-8")
    icon_path = str(icon.resolve()).replace("\\", "\\\\")
    command = desktop_exec(binary)
    if "%" in str(binary):
        command = "/usr/bin/env -- " + command
    launcher = template.replace("Exec=/usr/bin/nodus", f"Exec={command}")
    entry.write_text(launcher.replace(f"\nIcon={APP_ID}\n", f"\nIcon={icon_path}\n"), encoding="utf-8")
    print(f"Installed {entry}")


if __name__ == "__main__":
    main()
