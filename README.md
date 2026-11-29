# In the Box

In the Box combines Color Distortion Ultra, Hyacinth Ultra, Real Summer and
Starried in a single plug-in. It registers both **In The Box (Audio)** and
**In The Box (Midi)** in your host.

The five-position chain holds two independent Color Distortion Ultra instances,
Hyacinth Ultra, Real Summer and Starried. Reorder modules with the slot strip or
Move earlier / Move later controls. Rack presets retain the complete chain;
individual modules also retain their own preset browsers.

Hyacinth Ultra layers three selectable engines with per-oscillator voice limits,
four envelopes, four LFOs, two filters and phase/ring modulation. Its factory
sounds use multiple engines and modulation routes. Color Distortion Ultra adds
three oscillators, envelopes, filters, LFOs and its color-transform controls.
Real Summer provides tape and transformer saturation with optional true-peak
limiting. Starried contains the Quantum Walk, Complex Interference and Thermal
Motion reverbs.

Use Rack overview to see multiple modules. Drag a source handle onto another
module's highlighted control, or edit a route in Connections. Cross-module
routes are saved with the rack, stay attached when modules move, and are removed
when a connected module is removed or its individual preset is replaced.

## Build

On macOS, install Python 3.11 or later, Rust 1.92 or later and Xcode Command Line
Tools. Then run:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
python3 Build.py
```

`Cargo.lock` pins the dependencies. The build creates the universal Apple Silicon
and Intel VST3 at `dist/In the Box.vst3` with a local signature. It does not install
or launch it. Developer ID signing and notarization of public downloads are
separate distributor steps. See `BUILD-VST3.md` for the offline source package.

## Source and licenses

Project-authored source and artwork are available under Apache-2.0 unless an
included component specifies other terms. The distributed VST3 and its
corresponding first-party source are also offered under GPL-3.0-only; see
`VST3-RELEASE-LICENSE.txt` and `COPYING`. Dependencies retain their own licenses.
`release-notices/ThirdPartyNotices` contains their accompanying notices.

The editable Blender scenes, baked images, font and build scripts are included.
`SOURCES.json` records the original components and artwork provenance.
