from pathlib import Path
import importlib.util,json,hashlib
import numpy as np
root=Path(__file__).resolve().parent.parent;folder=root/'reference';source=folder/'gravity.py';spec=importlib.util.spec_from_file_location('gravity_reference',source);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
fs=48000;rng=np.random.RandomState(18);n=512*360;t=np.arange(n)/fs
song=np.stack((.19*np.sin(2*np.pi*530*t)+.09*np.sin(2*np.pi*3100*t),.16*np.sin(2*np.pi*701*t)+.08*np.sin(2*np.pi*250*t)),axis=1).astype(np.float32)
song+=rng.normal(0,.007,song.shape).astype(np.float32);song.astype('<f4').tofile(folder/'input.f32le')
for name,params in list(m.PRESETS.items())+[('Automation',m.PRESETS['Collapse'])]:
 core=m.GravityCore(fs,2,params);chunks=[];states=[]
 for hop,start in enumerate(range(0,n,m.HOP)):
  p=dict(params)
  if name=='Automation':
   p=dict(m.PRESETS[list(m.PRESETS)[(hop//30)%4]])
   p.update(center=45. if hop%60<30 else 12000.,gravity=-1. if hop%90<30 else 1. if hop%90<60 else 0.,horizon=.25 if hop%20<10 else 12.,inertia=.012 if hop%40<20 else 2.,mass=float(hop%2),attack=float(hop%3==0),trim=6.,mix=(hop%5)/4.)
  chunks.append(core.process(song[start:start+m.HOP],p));states.append(dict(p=core.p.copy(),bend=core.meter['bend'],center=core.meter['center']))
 np.concatenate(chunks).astype('<f4').tofile(folder/(name.lower()+'.f32le'));(folder/(name.lower()+'.json')).write_text(json.dumps(states));print(name,'win sum',float(np.sum(core.win)),flush=True)
(folder/'provenance.json').write_text(json.dumps(dict(source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),sample_rate=fs,frames=n,cases=list(m.PRESETS)+['Automation']),indent=2)+'\n')
