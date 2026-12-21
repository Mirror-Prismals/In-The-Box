"""Build universal macOS plug-ins from the rack's sources without the rack host."""
import argparse
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve()
ARCHS = ("aarch64-apple-darwin", "x86_64-apple-darwin")
PRODUCTS = {
    "hyacinth": ("Original Hyacinth", "synth", "original-hyacinth"),
    "color": ("Color Distortion Original", None, "color-distortion-ultra"),
    "starried": ("Starried", "space", "starried"),
    "summer": ("Real Summer", "summer", "realsummer"),
}


def run(*args):
    subprocess.run(args, cwd=ROOT, check=True)


def build_binary(package, features, dest):
    # Copy the two slices immediately. All single-product features use the
    # same Cargo library name, so another build replaces the previous output.
    for arch in ARCHS:
        run("cargo", "build", "--locked", "--release", "--target", arch,
            "--target-dir", TARGET, "-p", package, "--lib", "--no-default-features",
            "--features", features)
    binary = "lib" + package.replace("-", "_") + ".dylib"
    run("lipo", "-create", *(TARGET / a / "release" / binary for a in ARCHS),
        "-output", dest)
    run("lipo", dest, "-verify_arch", "arm64", "x86_64")


def bundle(output, name, identifier, fmt, binary, product):
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    path = output / f"{name}.{fmt}"
    contents = path / "Contents"
    macos = contents / "MacOS"
    macos.mkdir(parents=True, exist_ok=True)
    shutil.copy2(binary, macos / name)
    info = dict(CFBundleExecutable=name, CFBundleName=name, CFBundlePackageType="BNDL",
                CFBundleIdentifier=f"audio.mira.{identifier}.{fmt}",
                CFBundleShortVersionString=version, CFBundleVersion=version,
                LSMinimumSystemVersion="12.0", NSHighResolutionCapable=True)
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))
    if product == "hyacinth":
        notices = contents / "Resources/ThirdParty"
        notices.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / "modules/hyacinth/crates/hyacinth-dsp/reference/quadrature/WebKit-LICENSE.txt",
                        notices / "Quadrature-WebKit-LICENSE.txt")
    run("codesign", "--force", "--sign", "-", path)
    run("codesign", "--verify", "--strict", path)
    print(path, flush=True)


def build(product, output):
    title, feature, identifier = PRODUCTS[product]
    with tempfile.TemporaryDirectory() as temp:
        binary = Path(temp) / "plugin"
        if feature:
            # Each format has its own ABI. CLAP must not link VST3 bindings.
            for fmt in ("vst3", "clap"):
                build_binary("individual", f"{feature},{fmt}", binary)
                bundle(output, title, identifier, fmt, binary, product)
        else:
            # Preserve the existing audio and MIDI class IDs and bundle IDs.
            for fmt in ("vst3", "clap"):
                for variant in ("audio", "midi"):
                    midi = variant == "midi"
                    build_binary("color-distortion-vst3", fmt + (",midi-instrument" if midi else ""), binary)
                    bundle(output, f"{title} ({variant})", identifier + ("-midi" if midi else ""),
                           fmt, binary, product)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("product", choices=[*PRODUCTS, "all"])
    parser.add_argument("--output", type=Path, default=ROOT / "dist/Individual")
    args = parser.parse_args()
    for product in PRODUCTS if args.product == "all" else [args.product]:
        build(product, args.output.resolve())
