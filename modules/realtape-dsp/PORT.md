# Real Tape 0.14 Rust port

`realtape-dsp` is a dependency-free Rust port of the optimized Real Tape 0.14 audio and processor paths. The C++ prototype is unchanged. The original source files used to generate the port and reference recordings are identified by SHA-256 in `reference/source-manifest.json`.

## Included

- Exact original 3 × 33 × 1025 orbit data and 7 × 33 × 21 correction data, plus Auto Gain correction/calibration data.
- Cached cubic orbit lookup and cached first/second antiderivatives; second-order ADAA.
- The 4× halfband path at 32–48 kHz, and original host-rate-dependent oversampling/FIR path above 48 kHz. ARM NEON kernels preserve the prototype’s lane/reduction order; other targets have scalar fallbacks.
- Eight-grain thermal/material model, two/refined-six relaxation iteration modes, deterministic seed, 64-sample material update cadence.
- Playback coloration, five tape speeds and transition slew, DC blocking, activation settling, stereo linked envelope and silence sleep/wake.
- Input/output trim smoothing, bounded linked trim movement, Auto Gain, mix, delay-aligned bypass and delta, 300 ms VU and peak/RMS telemetry.
- Original writable IDs 0–11 and 20, read-only IDs 12–19, full normalized/plain mappings, sample-accurate continuous automation curves and explicit simultaneous-trim precedence.
- The original 36/44/48/52/56-byte parameter state formats, finite-value validation, legacy defaults, retired engine selector handling, and transactional rejection of malformed state.
- f32 and f64 stereo block processing, f64 single-sample mono/stereo processing. No allocation or locks in the processing path; immutable prefix and playback data are initialized/shared during construction.

`Processor::new` returns an error outside 32–192 kHz. `Tape::new` asserts the same valid construction range. `activate`/`Tape::reset` settle the engine and belong outside normal audio rendering. The full-physics standalone reference experiments (`dynamicStep`, large mesh, record/playback coils) are not used by Real Tape's audio path and are not part of the stock DSP crate.

## API

```rust
use realtape_dsp::Processor;
let mut effect = Processor::new(48_000.0).unwrap();
effect.set_parameter(2, 0.35); // Record Drive, normalized
let audio = effect.process_sample([0.1, -0.1]);
let latency = effect.latency();
let state = effect.save_state();
effect.load_state(&state).unwrap();
```

`process_stereo_automated` and `process_stereo_f64_automated` accept per-parameter lanes. Continuous lanes interpolate from the previous block's value at sample −1. Two supplied trim lanes are honored independently, matching the C++ processor. `set_parameters` provides the same simultaneous-trim precedence for a parameter batch.

## Verification

Run from the workspace:

```
cargo test --release -p realtape-dsp
```

The checked-in fixtures were rendered by the original C++ code, not by the Rust implementation. Their generators are included in `reference/`.

- Tape oracle: 28,672 samples, 4096 at each of 32/44.1/48/88.2/96/176.4/192 kHz. Live drive, bias, temperature, speed, color, refined material quality, mix and Auto Gain changes. Maximum absolute difference was **0** against the source compiled with `-O2 -ffp-contract=off` on this Apple Silicon host.
- Actual original VST processor oracle: 16,384 sample values over 48/96 kHz stereo processing. Continuous parameter ramps, one-trim coupling, simultaneous two-trim overrides, speed, material quality, delta and bypass changes. Maximum absolute difference was **0**.
- Contract tests cover legacy/current state formats, failed-state atomicity, I/O-link limits, explicit two-lane automation, exact delayed bypass, delta subtraction, f32 block partition equivalence, transport, invalid input handling, normalized automation endpoints, zero rendering allocations, and silence sleep/wake.

Exact equality is observed evidence on this host/compiler, not a cross-platform floating-point guarantee. The tests use small tolerances for portability.

To regenerate fixtures, supply the original source directory. Full processor regeneration additionally needs a built Steinberg SDK library directory:

```
python3 reference/regenerate.py /path/to/RealTape-0.14 \
  --sdk /path/to/vst3sdk --libs /path/to/sdk/lib/Release
```

## VST3 wrapper and original interface

The companion `realtape-vst3` now exports **Real Tape 0.14.0** with the original processor class ID `39EF548BA8624158B2F33682B4849D1D`, original 21 numeric parameter IDs, units, flags, steps, string conversions, and binary component-state format. A raw VST3 processing adapter preserves double-precision audio, the original continuous automation curves, output meters, trim feedback and zero-length parameter flushes. It bypasses NIH's f32 audio/stepped-automation conversion. Applying state preserves running audio history, and merely starting processing does not reset the engine, matching the C++ processor.

`realtape-ui` reproduces the original AppKit editor in Rust, including the unchanged faceplate and layout, ten knobs, four toggles, typed fields, the three named profiles, linked trim gestures, VU meters, digital speed displays, accessibility and keyboard/scroll/drag behavior. Both the standalone comparison and actual hosted VST view are byte-identical PNG screenshots against the C++ original. See `../realtape-ui/PORT.md` and `../realtape-vst3/reference/` for host-validation details.

## Performance measurement

On the local Apple Silicon Mac, with the other long build paused, median wall time over three alternating runs of 1,048,576 mono samples:

| Rate | Original optimized C++ | Rust release | Rust / C++ |
|---|---:|---:|---:|
| 48 kHz | 0.136328 s | 0.157812 s | 1.158× |
| 96 kHz | 0.244170 s | 0.224760 s | 0.921× |
| 192 kHz | 0.330610 s | 0.293337 s | 0.887× |

The ARM NEON implementation is about 8–11% faster than the original at the two higher tested rates; **48 kHz remains about 16% slower**. These paths continue to match the strict C++ oracle exactly on this host. This port preserves the 0.14 algorithms/caches and uses explicit vector lanes rather than global unsafe fast-math. No Intel performance claim is made: x86 currently uses the scalar fallback. Earlier scalar-only and compilation-contended runs were superseded by this final comparison. This is one local microbenchmark, not a DAW CPU certification.

`reference/bench.cpp`, `examples/bench.rs`, and `reference/benchmark-macos-arm64.json` make the workload and raw runs inspectable. Both render the same deterministic two-tone signal through one tape engine, with identical fixed settings and no initialization time included. The compiler flags used for C++ were:

```
clang++ -std=c++17 -O3 -ffp-contract=fast -freciprocal-math \
  -fno-math-errno -fno-trapping-math -fno-signed-zeros -fassociative-math \
  -I /path/to/RealTape-0.14/source reference/bench.cpp -o tape-bench
cargo run --release -p realtape-dsp --example bench
```

The completed external-host suite is recorded in `../realtape-vst3/reference/host-report.json`: metadata, binary states, controller values, native UI image bytes and UI automation bridge match the original. Against the actual optimized distributed C++ binary, default/saved-state/history audio comparisons have maximum absolute errors of `7.62e-8`, `3.99e-7`, and `7.71e-8` respectively. This is separate from the zero-error strict C++ mathematical reference and reflects the original binary's floating-point contraction/reassociation. State restoration preserves its decoded physical values directly, avoiding an extra normalized-value roundtrip.
