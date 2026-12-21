"""Exercise the oversampled clipper with the limiter's exposed timing extremes."""
import numpy as np
from scipy import signal
import pathlib,tempfile,subprocess,json
root=pathlib.Path(__file__).resolve().parents[1];out=root/'output/soft-clipper-quality-20261211';runner='/private/tmp/itb-softclip-timing-runner';subprocess.run(['rustc','--edition=2021','-O',str(root/'tools/soft_clipper_audit_runner.rs'),'-o',runner],check=True)
h=signal.firwin(2*2048*64+1,1/64,window=('kaiser',12));rng=np.random.default_rng(6177);rows=[]
with tempfile.TemporaryDirectory() as tmp:
 p=pathlib.Path(tmp)
 for fs in [44100,48000,96000,192000]:
  n=4096;t=np.arange(n)
  for name,a in [('noise',rng.normal(0,4,(n,2))),('edge',np.column_stack([4*np.sin(2*np.pi*.4999*t+.37)]*2)),('impulses',np.column_stack([np.where(t%197==0,8.,0.)]*2))]:
   for attack,lookahead in [(.1,.25),(1.2,3.),(10.,.25),(10.,20.)]:
    for settings in [(.9,.1,1.),(.5,.001,1.)]:
     np.pad(a,((256,int(fs*.04)+2048),(0,0))).astype('float32').tofile(p/'in')
     m=json.loads(subprocess.check_output([runner,str(fs),'limited',str(p/'in'),str(p/'out'),*[str(v) for v in settings],str(attack),str(lookahead)]));y=np.fromfile(p/'out',dtype='float32').reshape(-1,2)
     peaks=[]
     for ch in range(2):
      z=np.zeros(len(y)*64);z[::64]=y[:,ch];peaks.append(float(20*np.log10(max(abs(signal.fftconvolve(z,h*64)).max(),1e-30))))
     rows.append(dict(fs=fs,signal=name,settings=settings,attack_ms=attack,lookahead_ms=lookahead,peak_dbtp=max(peaks),invalid=m['invalid']))
(out/'limiter-timing.json').write_text(json.dumps(rows,indent=2));worst=max(rows,key=lambda r:r['peak_dbtp']);print('Worst',worst);assert worst['peak_dbtp']<=-1;assert all(r['invalid']==0 for r in rows)
