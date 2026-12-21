# Katana

Native port of the supplied `contact_field.py` continuous `ContactField` path.
The prototype's standalone collision renderer and material-memory helpers are
not part of that active continuous signal path and are not substituted for it.

The 48 kHz model retains the structural modal forces and two-patch radiation,
Hertz actuator, contact texture and seeded NumPy-compatible random sequence,
loading follower, generated wave packets, five-source binaural Studio room,
and linked peak/RMS ceiling. It retains the prototype's PCM quantization.
Control ramps use the original inclusive 512-frame interpolation. Controls do
not restart the motion phase. Material, shape and specimen-pair changes rebuild
the model, as the prototype does. MIDI drives motion rate, capped at 1200 Hz;
Free mode exposes the prototype's manual rate. Metal resonances stay physical.

`tools/export_katana.py` generates the finite set of structural and radiation
coefficients and captures the setup RNG state. It requires NumPy only during
regeneration, never at runtime. `src/engines/data/katana/provenance.json` records
the source and coefficient hashes. No rendered source audio is used by the
instrument. The three `.i16le` files here are test-only original-source renders.

At 48 kHz the reference checks cover all three specimen presets, control ramps,
held texture and separation; maximum error is one 16-bit quantization step.
The native modal propagation uses double precision while the prototype stores
block propagation powers in complex64, so byte identity is not asserted.
Other host rates reconstruct the fixed model clock with a 96-tap, 1024-phase
windowed-sinc converter. The continuous core and room convolution use prepared
buffers; voice construction and specimen changes run on Hyacinth's existing
render worker, outside the hardware audio callback.
