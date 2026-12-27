# Circuit 2050

The ten DSP modules follow the matching `*_2050_LIVE.py` designs from
`Circuit_2050.zip`. The plug-in owns playback. Each active bank processes
one stereo frame at a time and refreshes coefficients every 64 host frames.
Keep the index order in `designs.rs` stable. Host parameter IDs and saved
modulation routes depend on it. Each design ends with wet mix and wet trim.

## Reproducing the audio fixture

`reference.f32` is test data only. Use the original Python designs at
48 kHz in the order listed in `designs.rs`. For each design run its core
with oversampling set to 1 and then 2. The following snippet uses the
design's core class as `Core` and appends the result to a single binary
file in design, oversampling, frame, channel order.

```python
x = np.array([[(i * 17 % 41 - 20) / 32, (i * 11 % 29 - 14) / 32]
              for i in range(2048)], dtype=np.float32)
params = {k: float(np.float32(v)) for k, v in next(iter(PRESETS.values())).items()}
for factor in (1, 2):
    model = Core(48000., 2, params.copy(), factor)
    y = model.process(x, params)
    output.write(y[::13].astype("<f4").tobytes())
```

The stereo fixture includes the 16-frame oversampling delay. Compare raw
output before any playback compensation. For longer Chaos comparisons,
sum the interpolation taps from newest to oldest in both implementations.
NumPy may reorder the additions in convolution. Even a rounding difference
in the upsampled signal can grow in the delayed feedback loop, especially
on Snarl. This check keeps the original feedback and containment intact.
