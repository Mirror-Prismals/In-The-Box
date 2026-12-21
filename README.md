# In The Box

[Download the rack](https://github.com/Mirror-Prismals/In-The-Box/releases/latest) for macOS. The VST3 registers **In The Box (Audio)** and **In The Box (Midi)**. Use two parallel chains of five slots, host external VST3s and route modulation between modules. For example, drag a Color Distortion envelope to a control on another plug-in.

## Individual plug-ins

The rack owns the engines and editors. Each individual release uses this same source, without loading the rack, the other products or the guest host. The downstream repositories pin a rack revision. Make changes here, then update each pin with `tools/individual_mirror.py`.

| Plug-in | Build selection | Includes |
| --- | --- | --- |
| [Original Hyacinth](https://github.com/Mirror-Prismals/Original-Hyacinth) | hyacinth | Three-engine synthesizer |
| [Color Distortion Original](https://github.com/Mirror-Prismals/Color-Distortion-Original) | color | Audio and MIDI versions |
| [Starried](https://github.com/Mirror-Prismals/Starried) | starried | Quantum Walk, Complex Interference and Thermal Motion reverb |
| [Real Summer](https://github.com/Mirror-Prismals/Real-Summer) | summer | Stereo processor, multitrack master and relay |

## Opening older sessions

Chorima and Vinyl Sim are unavailable in 0.9.0. Their slots load empty and their connections are disabled. Keep a copy of older projects before saving them in this release. Install Real Summer if your session uses its Master or Relay. The VST3 class IDs for those two now ship exclusively with Real Summer.

## Build on macOS

Use Xcode command line tools, Python 3.11+ and recent stable Rust. Run the commands from the checkout.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
python3 Build.py
python3 tools/build_individual.py all
```

Replace `all` with a build selection from the table for one product. Find the locally signed rack under `dist/` and the individual VST3 and CLAP bundles under `dist/Individual/`. Nothing is installed automatically. See [build details](BUILD-VST3.md) for offline builds and licenses.
