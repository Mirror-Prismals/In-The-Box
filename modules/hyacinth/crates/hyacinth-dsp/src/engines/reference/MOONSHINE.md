Moonshine native port
====================

Source: the user-supplied `monstrous_moonshine.py`, decoded without executing
the Pythonista wrapper. `moonshine.js` is the complete embedded JavaScript.
`data/moonshine.json` preserves its graded trace and ratio data;
`data/moonshine_masks.rs` preserves all 98,280 subgroup masks.

The native engine appends index 19, leaving existing engine indices unchanged.
It retains the deterministic stereo probe, 48 harmonic grades, orbit/morph
equations, shared stereo peak normalization, 45 ms linear waveform crossfades,
6 ms crossfade scheduling offset, 8 ms pitch smoothing and 15 ms level smoothing.
The source's animation-frame refresh becomes a deterministic 95 ms audio clock.
Motion starts at transport time zero instead of the browser's wall-clock epoch.

Native playback reconstructs each spectrum into a 2,048-sample periodic table
and interpolates it. It does not emulate Web Audio's implementation-dependent
oscillator internals; sample-for-sample browser PCM identity is not claimed.
Harmonics above 45% of the sample rate are excluded as in the source.
Native mode is monophonic; explicit Hyacinth voice counts use its existing per-note polyphony and envelopes. The original five
starting presets and live stereo harmonic/cycle displays are available.

The subgroup's 25-bit integer is exposed as an exact 24-bit low word plus a
central-sign control because host FloatParam values cannot represent all
25-bit integers. Combining them recovers every original subgroup selection.
The full Monster matrices are not implemented by either version.

Validation: `moonshine_reference.json` contains probes and normalized waveform
samples evaluated by the original JavaScript for all 12 classes and subgroup
orbit, across seven subgroup selections. Native tests compare trace, order,
weights, all stereo probe bins and reconstructed cycle samples. Additional
tests cover MIDI/release at 44.1, 48 and 96 kHz.
