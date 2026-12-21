# Surprise

The supplied COUNTERFACTUAL / 2050 LIVE prototype is the reference for the shared native Surprise filter in Hyacinth and Color Distortion. The decoder, song player, and Pythonista interface are replaced by the plug-in's existing audio routing and native controls.

The native core preserves the 2048-point square-root Hann WOLA, 512-frame hop, causal local phase predictor, sample-accurate stereo recurrence search, confidence learning, forgetting, parameter smoothing, and source wet limiter. All nine controls and all four presets retain the supplied values and ranges. Blue/orange meters show input/residual bands. Reset learning clears the model; bypass retains learning. Transport changes clear the stream and learning.

Scheduling is selected per law from the host buffer budget, rather than imposing one pipeline delay on every filter. At 48 kHz with a 128–1024-frame maximum host block:

| Law | Execution | Fixed samples | Fixed latency |
| --- | --- | ---: | ---: |
| Surprise | Worker | 2560 | 53.33 ms |
| Thermal | Inline | 2048 | 42.67 ms |
| Gravity | Inline | 2048 | 42.67 ms |
| Temporal | Inline | 2048 | 42.67 ms |

The inline path contains 1536 frames of WOLA alignment and 512 frames of hop collection. It has no worker-queue padding. Surprise retains 512 more frames for recurrence-search scheduling. Gravity's inline threshold is 64 frames at 48 kHz; Thermal/Temporal use 128 frames. Thresholds scale with sample rate. Smaller host budgets use prepared worker paths to avoid concentrating FFT work in tiny callbacks. Blocks larger than the worker interval use inline processing, including Surprise. Offline processing uses the same per-configuration reported timing as live playback, with synchronous computation. All buffers and models are prepared at setup; switching laws never allocates DSP state or waits for a worker on the audio thread.

Parallel routing aligns each branch to its actual maximum; serial routing sums the actual selected latencies. Bypass, external through-input, MIDI routing, and host compensation use those values. Each expanded controls panel displays its configured filter latency. Legacy parameter IDs and ranges remain unchanged.

`tools/reference.py` generates five stereo captures from `counterfactual.py`: the four presets and continuous preset/control automation. The native reference test compares every sample and exact recurrence lag. Observed maximum difference is 5.97e-8 (automation); the fixed presets agree within 1.6e-16. Streaming tests cover exact dry latency, cleared tails, all parallel/serial filter graphs, channel isolation, and worker/offline equality.

## Native optimization and verification

Surprise packs stereo correlation into complex transforms, reuses the reference transform/energy across candidate refinements, and combines history power accumulation with input packing. Temporal combines left/right inverse transforms, reducing its band inverse FFT count from 32 to 16. Source reference comparisons remain within their original tolerances and recurrence lags remain unchanged.

On macOS, spectral helpers request user-interactive QoS. Callbacks larger than the stream's scheduling interval use the same preallocated core synchronously, avoiding an impossible worker deadline inside one host callback. Setup propagates the host's maximum buffer size to both products. Neither path waits for a helper on the audio thread. Reporting follows each law’s configured schedule; offline processing retains that configured alignment.

The ignored wall-clock stress test drives four full-memory Surprise workers alongside four inline Temporal filters through 128–512-frame callbacks. It passed with zero late hops and exact offline/live waveform agreement. Routing tests cover all pairs of laws, serial/parallel orders, small/large host plans, clean schedule changes, and impulse-measured latency. Small-buffer worker plans are separately compared to offline references.

Run `cargo run --release -p surprise-dsp --example profile` for per-core timing, and `cargo test --release -p surprise-dsp --lib mixed_schedules_meet_callback_deadlines_with_full_history -- --ignored --nocapture` for the deadline stress test.

A 48 kHz local profile (1,400 measured hops after warm-up, deterministic stereo noise) observed Surprise's full-memory search p99 fall from approximately 2.94 ms to 1.93 ms, and Temporal/Liquid median hop processing from 0.515 ms to 0.333 ms. These are measurements on the development machine, not cross-platform deadline guarantees.


## Selectable STFT windows

Each expanded filter panel exposes **Analysis window: 512 / 1024 / 2048 samples**.
The hop remains one quarter of the selected window. 2048 is the default for older
patches. The choice is saved per filter in both products; changing it clears the
filter history and updates host compensation, routing alignment, bypass, and the
latency readout. It is a configuration control rather than an automation lane.

At 48 kHz with a maximum host buffer of 128–512 frames:

| Window | Gravity / Thermal / Temporal | Surprise with worker |
|---|---:|---:|
| 512 | 512 samples / 10.67 ms | 1280 samples / 26.67 ms |
| 1024 | 1024 samples / 21.33 ms | 1536 samples / 32.00 ms |
| 2048 | 2048 samples / 42.67 ms | 2560 samples / 53.33 ms |

These are fixed filter delays, excluding the device/host buffers, other modules,
and Temporal's intentional wet travel time. Small callback budgets can use
workers for the other laws too. When a host callback exceeds a selected window's
worker scheduling interval, that law runs inline, so the panel's actual value may
be lower than the worker column. All sample delays scale in milliseconds with
sample rate.

Smaller windows trade frequency detail and bass tracking for faster response;
they are not claimed to sound identical to 2048. They use the original processing
laws with the selected window/hop, including window-specific normalization and
band tables. The supplied Python algorithms are compared at both new sizes while
cycling all four presets. Transform plans and maximum storage are prepared at
setup; a counting-allocator test verifies that changes and processing allocate
nothing. Impulse tests cover dry/neutral output, host buffer plans, sample rates,
mixed-window serial/parallel routing, and clean changes.

Regenerate the new reference captures with `tools/window_reference.py` using
Python + NumPy. Run `cargo run --release -p surprise-dsp --example inline_profile`
to compare callback timing at all three sizes.

The 512-window wall-clock run used four full-memory Surprise workers and four inline Temporal filters, with 128–512-frame callbacks over 15.5 seconds of stereo noise. The initial 512-frame Surprise worker margin produced occasional late hops; the selected 768-frame margin passed with zero late hops and exact offline/live waveform agreement. This is scheduling evidence on the development machine, not a hard realtime guarantee for every host.
