"""Bake physical coefficients, never source audio, from the supplied Katana prototype."""
from pathlib import Path
import importlib.util,sys,struct,zlib,json,hashlib,time
import numpy as np
root=Path(__file__).resolve().parent.parent
source=root/'reference/katana/contact_field.py'
spec=importlib.util.spec_from_file_location('katana_reference',source);m=importlib.util.module_from_spec(spec);sys.modules[spec.name]=m;spec.loader.exec_module(m)
out=root/'src/engines/data/katana';out.mkdir(parents=True,exist_ok=True)
materials=list(m.MATERIALS);shapes=list(m.SHAPES)
variants=[(.88,1.,.66,1.02),(.79,.88,.53,-.97),(1.18,1.35,.66,1.02),(.81,1.03,.53,-.97)]
U=lambda n:struct.pack('<I',int(n))
F=lambda v:struct.pack('<d',float(v))
def vector(a):a=np.asarray(a,dtype='<f8');return U(a.size)+a.tobytes()
def pack_body(b,position):
 p=b.port(position);modes=np.column_stack((b.freqs,b.decays,b.modal_masses,p.normal,p.tangent,b._radiation[0].real,b._radiation[0].imag,b._radiation[1].real,b._radiation[1].imag))
 meta=[b.mass,b.hardness,m._contact_radius(b),b.young,b.poisson,b._local_scale,position]
 return np.asarray(meta,dtype='<f8').tobytes()+U(len(modes))+modes.astype('<f8').tobytes()+vector(b._local_ir)
bodies=[];encoded=[]
for variant,(length,size,position,view) in enumerate(variants):
 for material in materials:
  for shape in shapes:
   b=m.make_structure(material,shape,length,size,48000,view);bodies.append(b);encoded.append(pack_body(b,position))
 print('Structural coefficient family',variant+1,'/ 4',flush=True)
bodydata=U(len(encoded))+b''.join(encoded);(out/'bodies.z').write_bytes(zlib.compress(bodydata,9))
# Only the three prototype dimension pairs change the room geometry.
pairs=[(0,1),(2,3),(0,3)];rooms=[]
for a,b in pairs:
 ears=m.AcousticPath([bodies[a*24],bodies[b*24]],48000)
 rooms.append(U(ears.kernel.shape[-1])+ears.kernel.astype('<f8').tobytes())
(out/'rooms.z').write_bytes(zlib.compress(U(3)+b''.join(rooms)+vector(m._clash_band(48000,1800,9000)),9))
packets=[]
for preset,(va,vb) in enumerate(pairs):
 for ma in range(6):
  for sa in range(4):
   a=bodies[va*24+ma*4+sa]
   for mb in range(6):
    for sb in range(4):
     b=bodies[vb*24+mb*4+sb];rng=np.random.RandomState(4709);hard=np.sqrt(a.hardness*b.hardness);data=b''
     for body,pos in [(a,.66),(b,.53)]:
      d,h,g=m._clash_packet(body,pos,48000,rng,hard);data+=vector(d*g)+vector(h*g)
     state=rng.get_state();data+=np.asarray(state[1],dtype='<u4').tobytes()+U(state[2])+U(state[3])+F(state[4]);packets.append(zlib.compress(data,6))
 print('Contact radiation coefficient family',preset+1,'/ 3',flush=True)
offsets=[0]
for p in packets:offsets.append(offsets[-1]+len(p))
(out/'packets.bin').write_bytes(U(len(packets))+b''.join(U(x) for x in offsets)+b''.join(packets))
# Independent full-source continuous renders for port verification.
ref=root/'reference/katana'
for name,pair in [('swords',m.SWORDS),('pipes',m.PIPES),('mixed',(m.SWORDS[0],m.PIPES[1]))]:
 engine=m.ContactField(pair);chunks=[];control=m.DEFAULT.copy()
 for i in range(16):
  if i==6:control.update(rate=0.,depth=0.,position=.04,texture=.8)
  if i==11:control.update(position=-.5,texture=0.)
  chunks.append(engine.render(512,control))
 (ref/(name+'.i16le')).write_bytes(np.concatenate(chunks).astype('<i2').tobytes())
 print('Reference',name,flush=True)
manifest={'source_sha256':hashlib.sha256(source.read_bytes()).hexdigest(),'model_rate':48000,'block':512,'materials':materials,'shapes':shapes,'variants':variants,'coefficients':{p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in out.iterdir() if p.name != "provenance.json"},'note':'Only physical and generated radiation/filter coefficients are bundled. Runtime output is newly synthesized.'}
(out/'provenance.json').write_text(json.dumps(manifest,indent=2)+'\n')
print('Coefficient bytes',sum(p.stat().st_size for p in out.iterdir()),flush=True)
