"""Independent fixed-ceiling audit across adjustable attack/lookahead settings."""
import numpy as np
from scipy import signal
import pathlib,tempfile,subprocess,json,hashlib
root=pathlib.Path(__file__).resolve().parents[1];out=root/'output/limiter-timing-20261211';out.mkdir(parents=True,exist_ok=True)
runner='/private/tmp/itb-timing-audit-runner';subprocess.run(['rustc','--edition=2021','-O',str(root/'tools/limiter_audit_runner.rs'),'-o',runner],check=True)
h=signal.firwin(2*4096*32+1,1/32,window=('kaiser',12));rng=np.random.default_rng(5117);rows=[]
source_hash=hashlib.sha256((root/'src/true_peak.rs').read_bytes()).hexdigest()
with tempfile.TemporaryDirectory() as tmp:
 tmp=pathlib.Path(tmp)
 for fs in [44100,48000,96000,192000]:
  n=4096;t=np.arange(n);noise=rng.normal(size=n);impulses=np.zeros(n);impulses[::257]=1
  signals={'noise':noise,'impulses':impulses,'edge':np.sin(2*np.pi*.49*t+.37),'extreme_edge':np.sin(2*np.pi*.4999*t+.37),'bass_high':np.sin(2*np.pi*41*t/fs)+.3*np.sin(2*np.pi*.47*t),'square':signal.square(2*np.pi*113*t/fs)}
  for attack in [.1,1.2,4.,10.]:
   for lookahead in [.25,3.,20.]:
    for name,a in signals.items():
     a=a/max(abs(a).max(),1e-12)*4
     x=np.pad(np.column_stack([a,-.7*a]),((256,int(fs*.03)+1024),(0,0))).astype('float32');x.tofile(tmp/'in')
     meta=json.loads(subprocess.check_output([runner,str(fs),'-1','10',str(tmp/'in'),str(tmp/'out'),'fixed',str(attack),str(lookahead)]))
     y=np.fromfile(tmp/'out',dtype='float32').reshape(-1,3);z=np.zeros(len(y)*32);z[::32]=y[:,0]
     pk=float(20*np.log10(abs(signal.fftconvolve(z,h*32)).max()))
     rows.append(dict(fs=fs,attack_ms=attack,lookahead_ms=lookahead,signal=name,latency_frames=meta['latency'],peak_dbtp=pk,invalid=meta['invalid'],stereo_error=float(np.max(abs(y[:,1]+.7*y[:,0])))))
(out/'results.json').write_text(json.dumps(dict(source_sha256=source_hash,cases=rows),indent=2))
worst=max(rows,key=lambda r:r['peak_dbtp']);print('worst',worst);print('failures',sum(r['peak_dbtp']>-1 for r in rows),'of',len(rows))
assert worst['peak_dbtp']<=-1,worst
assert all(r['invalid']==0 and r['stereo_error']<1e-6 for r in rows)
assert hashlib.sha256((root/'src/true_peak.rs').read_bytes()).hexdigest()==source_hash
