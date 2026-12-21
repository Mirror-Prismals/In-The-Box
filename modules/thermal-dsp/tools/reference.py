from pathlib import Path
import importlib.util,json,hashlib
import numpy as np
root=Path(__file__).resolve().parent.parent;folder=root/'reference';source=folder/'phase.py';spec=importlib.util.spec_from_file_location('thermal_reference',source);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
fs=48000;rng=np.random.RandomState(18);n=512*360;t=np.arange(n)/fs
song=np.stack((.19*np.sin(2*np.pi*530*t)+.09*np.sin(2*np.pi*3100*t),.16*np.sin(2*np.pi*701*t)+.08*np.sin(2*np.pi*250*t)),axis=1).astype(np.float32)
song+=rng.normal(0,.007,song.shape).astype(np.float32);song.astype('<f4').tofile(folder/'input.f32le')
for name,params in list(m.PRESETS.items())+[('Automation',m.PRESETS['Liquid'])]:
 core=m.PhaseCore(fs,2,params);chunks=[];states=[]
 for hop,start in enumerate(range(0,n,m.HOP)):
  p=dict(params)
  if name=='Automation':
   p=dict(m.PRESETS[list(m.PRESETS)[(hop//30)%4]])
   p.update(temperature=(hop%90)/89.,pressure=float((hop//20)%2),lattice=50. if hop%60<30 else 1000.,trim=6.,mix=(hop%5)/4.)
  if hop==190:core.reset_motion()
  chunks.append(core.process(song[start:start+m.HOP],p));states.append(dict(p=core.p.copy(),motion=core.meter['motion'],weights=core.meter['weights']))
 np.concatenate(chunks).astype('<f4').tofile(folder/(name.lower()+'.f32le'));(folder/(name.lower()+'.json')).write_text(json.dumps(states));print(name,flush=True)
(folder/'provenance.json').write_text(json.dumps(dict(source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),sample_rate=fs,frames=n,cases=list(m.PRESETS)+['Automation']),indent=2)+'\n')
