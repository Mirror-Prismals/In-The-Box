# Soda

Native port of the supplied `cavitation.py` two-fluid instrument. The original
reference source and its SHA-256 are retained beside the test fixtures. NumPy
is needed only to regenerate those fixtures, never to run the native plugin.

The engine retains the regularized Rayleigh–Plesset bubble coordinates,
adaptive 1/2/4 radial substeps, gas/vapor populations, retuning actuator,
correlated pressure turbulence, seeded MT19937 sequence, cavity nucleation,
breakup and coalescence rules, and the 12-sample delayed cloud-pressure loop.
Two independently selected liquids and Hydrophone/Surface listening preserve
the prototype's propagation/echo paths, listening filters, linked peak/RMS
ceiling, soft output knee, and PCM conversion. No source audio or wavetable is
used. The six original regime settings are included.

The model keeps the prototype's 48 kHz clock, 480-frame control/population
boundaries, and exclusive-start/inclusive-end parameter ramps. Host block
sizes do not change those boundaries. A prepared 96-tap, 1024-phase sinc
converter reconstructs the fixed clock at other host rates. Filter recurrences
replace FFT-based evaluation of the same first-order exponential filters.
Continuous controls preserve phase and radial state; changing either liquid or
the listener rebuilds the model. Fresh resets the original seed and states.
MIDI drives the pressure-cycle frequency (maximum 1000 Hz) and pressure gate;
manual Hold and the pressure pad expose the original Free-mode interaction.

`tools/reference_soda.py` renders seven 0.96-second control trajectories and
captures 42 independent source-state checkpoints. A separate seeded checkpoint
exercises coalescence. Checkpoints verify one full native block from identical
states against the source, including audio, radial displacement and population
events. Gentle regimes and the Cavitation trajectory agree closely over their
full windows. Jet Organ and Cloud Chorus amplify floating-point differences
into different collapse timings over sustained renders; byte identity is not
asserted for those trajectories. The checkpoint checks distinguish this
sensitivity from errors in the equations or event logic.

The native core uses prepared buffers on Hyacinth's existing render worker;
no Python, Objective-C, allocation, or eigenvalue calculation is required by
the steady-state synthesis loop. Voice/model construction stays on that worker.
