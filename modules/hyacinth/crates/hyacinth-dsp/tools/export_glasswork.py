"""Glasswork geometry/coefficient bake and independent Python reference renders."""
from pathlib import Path
import importlib.util,sys,json,struct,zlib,hashlib
import numpy as np
root=Path(__file__).resolve().parent.parent;folder=root/'reference/glasswork';source=folder/'cleavage.py'
spec=importlib.util.spec_from_file_location('glasswork_reference',source);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
out=root/'src/engines/data/glasswork';out.mkdir(parents=True,exist_ok=True)
U=lambda n:struct.pack('<I',int(n))
F=lambda v:struct.pack('<d',float(v))
def vec(a):a=np.asarray(a,dtype='<f8');return U(a.size)+a.tobytes()
def rng(r):s=r.get_state();return np.asarray(s[1],dtype='<u4').tobytes()+U(s[2])+U(s[3])+F(s[4])
materials=list(m.GLASS);shapes=list(m.SHAPES);rooms=list(m.ROOMS);plates=[];data=[]
for side in range(2):
 for material in materials:
  for shape in shapes:
   p=m.GlassPlate(material,shape,2607+side,(.47,-.61)[side]);plates.append(p)
   meta=[p.mat.E,p.mat.rho,p.mat.nu,p.mat.Kic,p.mat.loss,p.length,p.width,p.thick,p.mass,p.massnorm,p.vol,p.Gc,p.crack_speed]
   d=U(p.nm)+U(len(p.damage))+np.asarray(meta,dtype='<f8').tobytes()
   for a in [p.mx,p.my,p.omega0,p.threshold,p.fatigue,p.mid,p.seg,p.direction,p.bonds,p.moment,p.rad0.real,p.nodes,p.edges]:d+=vec(a)
   for adj,weight in zip(p.adj,p.weights):d+=vec(adj)+vec(weight)
   d+=rng(p.rng);data.append(d)
 print('Plate family',side,flush=True)
(out/'plates.z').write_bytes(zlib.compress(U(32)+b''.join(data),9))
kernels=[]
for a in range(4):
 for b in range(4):
  for room in rooms:
   scene=m.AcousticPath([plates[a],plates[16+b]],48000,m.ListeningScene(room,.85,9.))
   kernels.append(zlib.compress(U(scene.kernel.shape[-1])+scene.kernel.astype('<f8').tobytes(),9))
 print('Room geometries',a+1,'/4',flush=True)
offsets=[0]
for d in kernels:offsets.append(offsets[-1]+len(d))
(out/'rooms.bin').write_bytes(U(len(kernels))+b''.join(U(x) for x in offsets)+b''.join(kernels))
# Waveform, damage, energy and modal-state references. Original source only.
cases=[('default','Soda lime','Pane','Shard','Studio',{}),('hairline','Borosilicate','Tile','Pane','Open air',m.PRESETS['Hairline']),('chain','Soda lime','Pane','Shard','Studio',m.PRESETS['Chain reaction']),('motor','Fused silica','Shard','Tile','Hall',m.PRESETS['Crystal motor']),('white','Lead glass','Slab','Pane','Studio',m.PRESETS['White fracture']),('collapse','Soda lime','Pane','Pane','Open air',m.PRESETS['Collapse'])]
reports=[]
for name,mat,a,b,room,overrides in cases:
 e=m.Cleavage(mat,a,b,room);controls=m.DEFAULT.copy();controls.update(overrides);chunks=[];state=[]
 for block in range(64):
  controls['gate']=0. if block<2 or block>=48 else 1.
  if block==32:controls['position']=.68;controls['sweep']=.7
  chunks.append(e.render(480,controls))
  state.append({'metrics':e.metrics,'damage':[e.a.damage.tolist(),e.b.damage.tolist()],'phase':e.phase,'travel':e.travel,'q':[(p.V@(p.z.imag/p.wd)).tolist() for p in (e.a,e.b)],'v':[(p.V@(p.z.real-p.gamma*p.z.imag/p.wd)).tolist() for p in (e.a,e.b)]})
 (folder/(name+'.i16le')).write_bytes(np.concatenate(chunks).astype('<i2').tobytes());(folder/(name+'.json.z')).write_bytes(zlib.compress(json.dumps(state).encode(),9));reports.append(dict(name=name,material=mat,shape_a=a,shape_b=b,room=room,overrides=overrides,total=e.metrics['total']))
 print(name,e.metrics,flush=True)
manifest=dict(source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),rate=48000,block=480,tick=48,materials=materials,shapes=shapes,rooms=rooms,cases=reports,coefficients={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in out.iterdir() if p.name!='provenance.json'})
(out/'provenance.json').write_text(json.dumps(manifest,indent=2)+'\n');(folder/'provenance.json').write_text(json.dumps(manifest,indent=2)+'\n');print('Coefficient bytes',sum(p.stat().st_size for p in out.iterdir()),flush=True)
