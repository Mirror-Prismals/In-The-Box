"""Seeded adversarial band-edge bursts; independently reconstructed including FIR tails."""
import numpy as np
from scipy import signal
import pathlib,tempfile,subprocess,json,hashlib
root=pathlib.Path(__file__).resolve().parents[1];out=root/'output/limiter-ceiling-fix-20261211'
runner='/private/tmp/itb-limiter-random-runner';subprocess.run(['rustc','--edition=2021','-O',str(root/'tools/limiter_audit_runner.rs'),'-o',runner],check=True)
rng=np.random.default_rng(1921770);rows=[];h=signal.firwin(2*4096*32+1,1/32,window=('kaiser',12))
with tempfile.TemporaryDirectory() as tmp:
 tmp=pathlib.Path(tmp)
 for case in range(120):
  fs=int(rng.choice([44100,48000,96000,192000]));n=int(rng.integers(64,8192));freq=float(rng.uniform(.46,.5));phase=float(rng.uniform(0,2*np.pi));t=np.arange(n)
  a=np.sin(2*np.pi*freq*t+phase)
  if case%3==0:a+=.7*np.sin(2*np.pi*rng.uniform(.4,.5)*t+rng.uniform(0,6.28))
  if case%4==0:a*=np.hanning(n)
  c=float(rng.choice([-1,-6,-18]));drive=float(rng.choice([3,12,24]));r=float(rng.choice([1,10,80,500,2000]))
  a=a/max(abs(a).max(),1e-12)*10**((c+drive)/20)
  x=np.pad(np.column_stack([a,-.7*a]),((256,2048),(0,0))).astype('float32');x.tofile(tmp/'in')
  subprocess.check_output([runner,str(fs),str(c),str(r),str(tmp/'in'),str(tmp/'out')])
  y=np.fromfile(tmp/'out',dtype='float32').reshape(-1,3)[:,0];z=np.zeros(len(y)*32);z[::32]=y
  pk=float(20*np.log10(abs(signal.fftconvolve(z,h*32)).max()))
  rows.append(dict(case=case,fs=fs,frequency_fraction=freq,phase=phase,burst_frames=n,ceiling_db=c,release_ms=r,drive_db=drive,peak_dbtp=pk,overshoot_db=pk-c))
(out/'random-edges.json').write_text(json.dumps(dict(source_sha256=hashlib.sha256((root/'src/true_peak.rs').read_bytes()).hexdigest(),cases=rows),indent=2))
worst=max(rows,key=lambda r:r['overshoot_db']);print('Worst',worst);assert worst['overshoot_db']<=0,worst
