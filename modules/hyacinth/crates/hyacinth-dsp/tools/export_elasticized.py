"""Bake only Elasticized's structural/filter coefficients; render Python test takes."""
from pathlib import Path
import importlib.util,struct,zlib,json,hashlib
import numpy as np
root=Path(__file__).resolve().parent.parent;folder=root/'reference/elasticized';source=folder/'traction.py'
spec=importlib.util.spec_from_file_location('elasticized_reference',source);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
out=root/'src/engines/data/elasticized';out.mkdir(parents=True,exist_ok=True)
U=lambda n:struct.pack('<I',int(n))
def vec(a):a=np.asarray(a,dtype='<f8');return U(a.size)+a.tobytes()
def complex_vec(a):return vec(np.stack((np.real(a),np.imag(a)),axis=-1))
bodies=[];data=[]
for name,(shape,length,size) in m.STEELS.items():
 b=m.make_structure('Steel',shape,length,size,48000,.68);bodies.append(b);ports=[b.port(.38),b.port(.62)]
 d=U(len(b.freqs))+vec([b.mass,b._local_scale])+vec(b._wd)+vec(b.decays)+complex_vec(b._readout)+complex_vec(b._powers)+vec((ports[0].tangent+ports[1].tangent)*.5)+vec(b._local_ir)
 for p in ports:
  for direction in ['normal','tangent']:
   ir,drive=b._kernel(p,direction);d+=vec(ir)+complex_vec(drive)
 data.append(d);print('Structural body',name,len(b.freqs),'modes',flush=True)
filters=[m._clash_band(48000,75.,2500.),m._clash_band(48000,700.,10500.),m._clash_band(48000,2300.,12300.),m._clash_band(48000,115.,3800.)]
(out/'bodies.z').write_bytes(zlib.compress(U(4)+b''.join(data)+b''.join(vec(h) for h in filters),9))
kernels=[]
for body in bodies:
 for room in m.ROOMS:
  dummy=type('RubberPose',(),{'length':.10,'view_angle':-.64})();ears=m.AcousticPath([body,dummy],48000,m.ListeningScene(room,.70,12.));kernels.append(zlib.compress(U(ears.kernel.shape[-1])+ears.kernel.astype('<f8').tobytes(),9))
 print('Room family',body.shape,flush=True)
offsets=[0]
for d in kernels:offsets.append(offsets[-1]+len(d))
(out/'rooms.bin').write_bytes(U(len(kernels))+b''.join(U(x) for x in offsets)+b''.join(kernels))
cases=[('default','Soft gum','Ribbon','Studio',{}),('grip','Soft gum','Ribbon','Studio',m.PRESETS['Grip']),('squeal','Tire','Tube','Hall',m.PRESETS['Squeal']),('chatter','Silicone','Slab','Open air',m.PRESETS['Chatter']),('rasp','Hard rubber','Rod','Studio',m.PRESETS['Rasp'])]
reports=[]
for name,rubber,steel,room,overrides in cases:
 e=m.Traction(rubber,steel,room);p=m.DEFAULT.copy();p.update(overrides);chunks=[];states=[]
 for block in range(80):
  p['contact']=0. if block<2 or block>=60 else 1.
  if block==40:p['compression']*=.8;p['speed']*=1.2
  chunks.append(e.render(512,p));states.append({'metrics':e.metrics,'phase':e.phase,'travel':e.travel,'neighbor':e.neighbor,'vmetal':e.vmetal,'patches':[dict(vars(x)) for x in e.patches],'z':np.stack((e.body._z.real,e.body._z.imag),axis=-1).tolist()})
 (folder/(name+'.i16le')).write_bytes(np.concatenate(chunks).astype('<i2').tobytes());(folder/(name+'.json.z')).write_bytes(zlib.compress(json.dumps(states).encode(),9));reports.append(dict(name=name,rubber=rubber,steel=steel,room=room,overrides=overrides));print(name,e.metrics,flush=True)
manifest=dict(source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),rate=48000,block=512,rubbers=list(m.RUBBERS),steels=list(m.STEELS),rooms=list(m.ROOMS),cases=reports,coefficients={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in out.iterdir() if p.name!='provenance.json'})
for p in [out/'provenance.json',folder/'provenance.json']:p.write_text(json.dumps(manifest,indent=2)+'\n')
print('Coefficient bytes',sum(p.stat().st_size for p in out.iterdir()),flush=True)
