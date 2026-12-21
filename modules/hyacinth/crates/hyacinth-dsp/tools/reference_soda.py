"""Render the supplied Soda source for native parity tests (NumPy build-time only)."""
from pathlib import Path
import importlib.util,sys,json,hashlib
import numpy as np
import zlib
root=Path(__file__).resolve().parent.parent
folder=root/'reference/soda';source=folder/'cavitation.py'
spec=importlib.util.spec_from_file_location('soda_reference',source);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
cases=[('default','Water','Water','Hydrophone',{}),('pearl','Water','Water','Hydrophone',m.PRESETS['Pearl']),('jet','Seawater','Glycerol mix','Hydrophone',m.PRESETS['Jet organ']),('cavitation','Water','Water','Hydrophone',m.PRESETS['Cavitation']),('submarine','Silicone oil','Water','Surface',m.PRESETS['Submarine']),('chorus','Water','Seawater','Surface',m.PRESETS['Cloud chorus']),('boil','Water','Water','Hydrophone',m.PRESETS['Free boil'])]
def snapshot(e):
 state=e.rng.get_state()
 return dict(params=e.params,phase=e.phase,turb=e.turb.tolist(),prev_couple=e.prev_couple.tolist(),births=e.births,splits=e.splits,merges=e.merges,sample_index=e.sample_index,
 bubbles=[{k:v for k,v in vars(b).items() if k!='liquid'} for b in e.bubbles],
 path=dict(buf=e.path.buf.tolist(),ptr=e.path.ptr,prev=e.path.prev.tolist(),hp=e.path.hp.tolist()),
 ceiling=dict(audio=e.ceiling.audio.tolist(),history=e.ceiling.history.tolist(),power=e.ceiling.power_history.tolist(),fast=e.ceiling.peak_reduction,slow=e.ceiling.body_reduction),
 rng=dict(state=state[1].tolist(),index=state[2],has_gauss=state[3],cached=state[4]))
reports=[]
for name,a,b,listener,overrides in cases:
 e=m.Cavitation(a,b,listener);control=m.DEFAULT.copy();control.update(overrides);chunks=[];states=[];checkpoints=[]
 for block in range(96):
  control['gate']=0. if block<2 or block>=72 else 1.
  if block==48:control['radius']*=.85;control['coupling']*=.6
  checkpoint=None
  if block%16==0:checkpoint=dict(before=snapshot(e),controls=control.copy())
  audio=e.render_float(480,control);chunks.append(audio)
  if checkpoint is not None:
   checkpoint.update(after=snapshot(e),audio=audio.tolist());checkpoints.append(checkpoint)
  states.append({'metrics':e.metrics,'snapshot':e.snapshot,'phase':e.phase,'bubbles':[[x.y,x.v,x.radius,x.fade,x.life,x.cooldown,x.last_volume_velocity,x.collapses,int(x.active)] for x in e.bubbles]})
 (folder/(name+'.f64le')).write_bytes(np.concatenate(chunks).astype('<f8').tobytes())
 (folder/(name+'.json')).write_text(json.dumps(states))
 (folder/(name+'.checkpoints.z')).write_bytes(zlib.compress(json.dumps(checkpoints).encode(),9))
 reports.append({'name':name,'liquid_a':a,'liquid_b':b,'listener':listener,'overrides':overrides,'births':e.births,'splits':e.splits,'merges':e.merges,'collapses':sum(x.collapses for x in e.bubbles)})
 print(name,reports[-1],flush=True)
(folder/'provenance.json').write_text(json.dumps({'source_sha256':hashlib.sha256(source.read_bytes()).hexdigest(),'rate':48000,'block':480,'cases':reports},indent=2)+'\n')
# Force a reproducible coalescence opportunity; the six musical presets need
# not happen to merge within their short reference windows.
for seed in range(10000):
 probe=np.random.RandomState(seed);probe.standard_normal(8*480)
 if probe.random()<.0045:break
e=m.Cavitation(seed=seed);control=m.DEFAULT.copy();control.update(rate=0.,depth=0.,bias=101.,flow=0.,gate=1.)
for b in e.bubbles:
 if b.vapor:b.active=True;b.fade=1.
checkpoint=dict(before=snapshot(e),controls=control.copy());audio=e.render_float(480,control)
checkpoint.update(after=snapshot(e),audio=audio.tolist());assert e.merges>0
(folder/'coalescence.checkpoints.z').write_bytes(zlib.compress(json.dumps([checkpoint]).encode(),9))
print('Coalescence checkpoint:',e.merges,'merge(s), seed',seed,flush=True)
