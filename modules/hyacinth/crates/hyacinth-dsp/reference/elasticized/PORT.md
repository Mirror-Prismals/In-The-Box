# Elasticized

Native port of the supplied `traction.py`, retaining its two generalized
Maxwell shear patches, adhesion/age law, Stribeck friction, separation/capture
conditions, finite sliding mass and strain history. Both patches retain the
preceding block's neighbor strain, and the actual steel modal velocity feeds
back into their backing drive with the original delay, scale and bound.

The original 48 kHz clock and 512-frame boundaries are preserved, including
exclusive-start/inclusive-end control ramps and unwrapped spatial travel.
The four rubber compounds, four steel specimens, all three acoustic spaces,
and four presets are included. Materials, specimen/room changes and Fresh
rebuild the model; continuous controls preserve phase, travel and contact state.

`tools/export_elasticized.py` generates the four structural models, two-port
Green functions, original complex64 modal propagation powers, analytic room
paths and zero-DC radiation filters. No sound recording or rendered source is
used by the instrument. Hashes identify the supplied reference and coefficient
files. NumPy is required to regenerate them, never to run the native plugin.

Native structural rendering preserves the source's held-force convolution,
float32 pressure additions and complex64 block propagation, including the
post-block modal-velocity feedback. Partitioned convolution evaluates the long
radiation/room filters with prepared workspaces. The driving noise remains
proportional to dissipated sliding power; separation and stick do not acquire
an unrelated noise source. The original linked peak/RMS ceiling, tanh stage
and PCM conversion are retained. Other host rates use the shared instrument
approach: a prepared 96-tap, 1024-phase sinc reconstruction of the fixed clock.

Five original-source trajectories cover all presets and compounds/specimens/
spaces, pressure and speed changes, release, patch extension and steel feedback.
The current native audio matches their 16-bit samples exactly. Tests allow one
quantization step for portability and independently check the physical state.
Further checks exercise all 48 compound/specimen/room combinations at extremes,
physical unloading and retained ringing, fresh state, MIDI gating and host rates.

Hyacinth's shared chassis exposes the original slip/compression pad, Hold
Contact and presets. The mechanism view uses actual shear extension and
stick/slip/contact state. The normal-motion rate follows MIDI up to 900 Hz;
its depth must be above zero to modulate normal compression. Slip drive stays
a physical backing velocity, rather than a playback speed or an imposed audio
pitch. Free mode retains all original manual controls. Standard MIDI polyphony
owns independent contact pairs per note. Synthesis uses prepared buffers on
Hyacinth's existing worker, outside the hardware audio callback.
