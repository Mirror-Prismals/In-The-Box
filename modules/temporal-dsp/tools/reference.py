from pathlib import Path
import importlib.util,json,hashlib
import numpy as np
root=Path(__file__).resolve().parent.parent;folder=root/'reference';source=folder/'refraction.py';spec=importlib.util.spec_from_file_location('temporal_reference',source);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
fs=48000;rng=np.random.RandomState(18);n=512*480;t=np.arange(n)/fs
song=np.stack((.19*np.sin(2*np.pi*100*t)+.09*np.sin(2*np.pi*3000*t),.16*np.sin(2*np.pi*701*t)+.08*np.sin(2*np.pi*9000*t)),axis=1).astype(np.float32)
song+=rng.normal(0,.007,song.shape).astype(np.float32);song[512*250:]=0.;song.astype('<f4').tofile(folder/'input.f32le')
for name,params in list(m.PRESETS.items())+[('Automation',m.PRESETS['Prism'])]:
 core=m.RefractionCore(fs,2,params);chunks=[];states=[]
 for hop,start in enumerate(range(0,n,m.HOP)):
  p=dict(params)
  if name=='Automation':
   p=dict(m.PRESETS[list(m.PRESETS)[(hop//40)%4]])
   p.update(density=1.5 if hop%80<40 else 0.,dispersion=-1. if hop%120<40 else 1. if hop%120<80 else 0.,curvature=-1. if hop%60<30 else 1.,compression=float(hop%2),recombine=float(hop%3==0),tide=float(hop%4<2),rate=.05 if hop%80<40 else 2.,trim=6.,mix=(hop%5)/4.)
  chunks.append(core.process(song[start:start+m.HOP],p));states.append(dict(p=core.p.copy(),delays=core.delay.tolist(),phase=core.phase,onset=core.onset,tail=core.tail_frames(p)))
 np.concatenate(chunks).astype('<f4').tofile(folder/(name.lower()+'.f32le'));(folder/(name.lower()+'.json')).write_text(json.dumps(states));print(name,flush=True)
(folder/'provenance.json').write_text(json.dumps(dict(source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),sample_rate=fs,frames=n,cases=list(m.PRESETS)+['Automation']),indent=2)+'\n')
