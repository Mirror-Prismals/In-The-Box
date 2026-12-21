# Glasswork

Native port of the supplied `cleavage.py`. The prototype's live plate network,
contact, damage and regrowth equations are retained. Its Pythonista audio host
and recorder are replaced by Hyacinth's existing instrument/DAW paths.

`tools/export_glasswork.py` bakes the original geometry, Griffith thresholds,
seeded flaw/fatigue distribution, polar-whitened bond basis, moment projections,
plate radiation coefficients and analytic room filters. These are coefficients,
not rendered sound. The source and generated data hashes are recorded in
`src/engines/data/glasswork/provenance.json`. There is no NumPy runtime dependency.
The four materials, independently chosen shapes and three rooms are supported.

The model retains the original 48 kHz clock, 480-frame control/mode boundaries,
48-frame fracture ticks, damage-dependent full stiffness matrix, retune schedule,
and phase/state conservation when the eigenbasis changes. A preallocated
symmetric Jacobi solver replaces NumPy's symmetric eigensolver. Off-diagonal
coupling and eigenvector changes are preserved. Each plate keeps its own RNG,
fatigue, refractory periods, stress redistribution, regrowth, crack-front pulses
and overlapping tails. RandomState-compatible Gaussian, exponential and gamma
draws preserve the fracture/Dirichlet stream; the latter follows the legacy
Marsaglia–Tsang algorithm documented in NumPy's legacy-distributions.c:
https://github.com/numpy/numpy/blob/main/numpy/random/src/legacy/legacy-distributions.c

Live contact forces and crack impulses drive the current plate modes. Two body
patches per plate and the compact contact dipole feed the original binaural room
response. The linked peak/RMS ceiling, tanh stage and PCM conversion are retained.
At other host rates the prepared 96-tap, 1024-phase converter reconstructs the
fixed model clock. No rendered audio or crack sample is part of the instrument.

Six original-source trajectories cover all five regimes, all four materials,
all shapes and rooms, retuning, damage, regeneration and release. The current
native renders match their PCM samples exactly and reproduce all fracture
counts; tests permit one 16-bit step for numerical portability. The source
trajectory's bond damage histories are also checked. Further tests exercise all
192 material/shape/room combinations at extreme settings, MIDI gating, host-rate
clocks, continuous state on control changes, regrowth and Fresh reset.

The shared Hyacinth chassis exposes a load/rate pad, Hold Load, Fresh Glass,
five original regimes, both actual damage networks and the original controls.
MIDI controls contact-cycle rate up to 650 Hz and gate. Free mode retains the
continuous specimen history until Fresh or a configuration change. Standard
Hyacinth MIDI polyphony gives each note its own specimen pair. Model setup,
mode updates and synthesis run on the existing worker; the steady-state render
uses prepared buffers and does not allocate on the hardware audio callback.
