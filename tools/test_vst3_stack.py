"""After a MinGW release build, run with the path of the packaged VST3.

Use a separate process per export so a stack overflow in one cannot hide
failure in the other. The stock API and factory enumeration alone do not
exercise the VST3 initialization path.
"""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile
import time

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("bundle", type=Path)
parser.add_argument("--target-dir", type=Path,
                    default=os.environ.get("CARGO_TARGET_DIR", root / "target"))
parser.add_argument("--stack", type=int, default=1048576)
mode = parser.add_mutually_exclusive_group()
mode.add_argument("--editor", action="store_true", help="Open and close the Windows editor twice")
mode.add_argument("--live10", action="store_true",
                  help="Test the editor with Live 10 Suite's bundled shader compiler preloaded")
args = parser.parse_args()
editor_args = ["--live10"] if args.live10 else ["--editor"] if args.editor else []
archives = args.target_dir.glob("release/build/in-the-box-*/out/libitb_vst_host.a")
libs = max(archives, key=lambda p: p.stat().st_mtime).parent
with tempfile.TemporaryDirectory() as tmp:
    exe = Path(tmp) / "stack.exe"
    subprocess.run([
        "g++", "-O2", "-std=c++17", "-DNOMINMAX", "-DRELEASE=1", "-DNDEBUG=1",
        "-DUNICODE", "-D_UNICODE", "-I", root / "modules/vst3-host",
        "-I", root / "support/Audio/Plugins/vendor/vst3sdk",
        root / "tools/vst3_stack.cpp", "-L", libs, "-Wl,--start-group",
        "-litb_vst_host", "-litb_vst_platform", "-Wl,--end-group", "-lole32",
        "-luser32", "-lshell32", "-lshlwapi", "-luuid", "-lversion",
        "-lcomctl32", f"-Wl,--stack,{args.stack}", "-o", exe,
    ], check=True)
    failures = []
    for kind in ("Midi", "Audio"):
        result = subprocess.run([exe, args.bundle.resolve(), kind, *editor_args], timeout=90)
        if result.returncode:
            failures.append(f"{kind} failed with {result.returncode:#x}")
    # Windows may hold the executable briefly after process exit.
    for attempt in range(30):
        try:
            exe.unlink()
            break
        except PermissionError:
            if attempt == 29:
                raise
            time.sleep(0.1)
    if failures:
        raise SystemExit("\n".join(failures))
