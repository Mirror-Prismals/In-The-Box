"""Generate small-window fixtures from the supplied Python algorithms.
Only FFT_SIZE and HOP change; each case automates all four original presets.
Run with Python + NumPy from this repository. Default 2048 parity has its own fixtures.
"""
from pathlib import Path
import importlib.util
import json
import hashlib
import numpy as np
root = Path(__file__).resolve().parents[2]
out = root / 'surprise-dsp/reference/windows'
out.mkdir(exist_ok=True)
fs = 48000
frames = 512 * 160
t = np.arange(frames) / fs
rng = np.random.RandomState(532)
x = np.column_stack((.18*np.sin(2*np.pi*530*t)+.08*np.sin(2*np.pi*3100*t),
                     .16*np.sin(2*np.pi*701*t)+.09*np.sin(2*np.pi*250*t)))
x += rng.normal(0, .006, x.shape)
x = x.astype(np.float32)
x.astype('<f4').tofile(out / 'input.f32le')
source_hashes = {}
for kind, filename, classname in [('surprise','counterfactual.py','CounterfactualCore'),
                                  ('thermal','phase.py','PhaseCore'),
                                  ('gravity','gravity.py','GravityCore'),
                                  ('temporal','refraction.py','RefractionCore')]:
    source = root / f'{kind}-dsp/reference' / filename
    source_hashes[kind] = hashlib.sha256(source.read_bytes()).hexdigest()
    spec = importlib.util.spec_from_file_location(f'{kind}_window_reference', source)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    for n in (512, 1024):
        m.FFT_SIZE, m.HOP = n, n//4
        presets = list(m.PRESETS.values())
        core = getattr(m, classname)(fs, 2, presets[0])
        blocks = []
        for start in range(0, len(x), m.HOP):
            p = presets[(start // 12288) % 4]
            blocks.append(core.process(x[start:start+m.HOP], p))
        np.concatenate(blocks).astype('<f4').tofile(out / f'{kind}-{n}.f32le')
        print(kind, n, flush=True)
(out/'provenance.json').write_text(json.dumps(dict(sample_rate=fs,frames=frames,windows=[512,1024],preset_switch_frames=12288,source_sha256=source_hashes),indent=2)+'\n')
