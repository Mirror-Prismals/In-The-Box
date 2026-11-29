# Building the VST3

The repository builds with Python 3.11+, Rust 1.92+ and Xcode Command Line Tools:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
python3 Build.py
```

The separate corresponding-source archive includes `third-party/` and an
additional `.cargo/config.toml` for completely offline dependency resolution.
The same `Build.py` works there without fetching Cargo packages. Editable
Blender scenes and baked runtime images are included; Blender is not needed to
build the shipped plug-in.

The public release is rebuilt from its tagged source with a path-remapping Rust
wrapper, then Developer ID signed and notarized. Developer credentials and
Keychain profiles are not part of the repository or source package. Locally
built bundles use an ad-hoc signature and remain usable for development.

Sources: https://github.com/Mirror-Prismals/In-The-Box

From a clean Git checkout, create a complete source archive with pinned Cargo
dependencies using:

```sh
python3 tools/package_source.py --output ../InTheBox-source-release
```

The output records the Git commit and Cargo.lock digest. It copies only committed
files before vendoring dependencies; local build folders and untracked files are
not packaged. The resulting source archive is suitable for mirroring alongside
the matching VST3 download.
