from pathlib import Path
import importlib.util,json,hashlib
import numpy as np
root=Path(__file__).resolve().parent.parent;folder=root/'reference';source=folder/'counterfactual.py';spec=importlib.util.spec_from_file_location('surprise_reference',source);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
fs=48000;n=63713;rng=np.random.RandomState(18);t=np.arange(n)/fs;a=np.zeros((n,2),np.float32)
for j,f in enumerate([170,440,92,1100,67,380,750]):
 start=int(j*n/7);end=min(n,start+int(.13*fs));tt=t[:end-start];env=np.exp(-tt*(15+j))*np.minimum(1,tt*250)
 a[start:end,0]+=(.32*np.sin(2*np.pi*f*tt)+.13*rng.randn(len(tt)))*env;a[start:end,1]+=(.26*np.sin(2*np.pi*f*tt+.42)+.11*rng.randn(len(tt)))*env
loop=a+rng.normal(0,.012,(n,2)).astype(np.float32);song=np.tile(loop,(6,1));song=song[:len(song)//m.HOP*m.HOP];song.astype('<f4').tofile(folder/'input.f32le')
reports=[]
for name,params in list(m.PRESETS.items())+[('Automation',m.PRESETS['Surprise'])]:
 core=m.CounterfactualCore(fs,2,params);chunks=[];states=[]
 for hop,start in enumerate(range(0,len(song),m.HOP)):
  p=dict(params)
  if name=='Automation':
   p=dict(m.PRESETS[list(m.PRESETS)[(hop//40)%4]])
   if hop%120>=80:p.update(focus=0.,mix=0. if hop%120>=100 else .5,trim=6.)
  chunks.append(core.process(song[start:start+m.HOP],p));states.append(dict(lag=core.lag,repeat=core.repeat_weight,p=core.p.copy(),confidence=core.meter['confidence']))
 np.concatenate(chunks).astype('<f4').tofile(folder/(name.lower()+'.f32le'));(folder/(name.lower()+'.json')).write_text(json.dumps(states));reports.append(dict(name=name,params=params));print(name,'lag',core.lag,'repeat',core.repeat_weight,flush=True)
(folder/'provenance.json').write_text(json.dumps(dict(source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),sample_rate=fs,period=n,frames=len(song),cases=reports),indent=2)+'\n')
