import numpy as np,subprocess,json,pathlib,tempfile
root=pathlib.Path(__file__).resolve().parents[1]
subprocess.run(["rustc","--edition=2021","-O",str(root/"tools/limiter_audit_runner.rs"),"-o","/private/tmp/itb-limiter-band-audit-runner"],check=True)
tmp=tempfile.TemporaryDirectory(); stem=str(pathlib.Path(tmp.name)/"band-edge")
rows=[]
from scipy import signal
def reconstruct(y,h,up=32):
 z=np.zeros(len(y)*up);z[::up]=y
 return signal.fftconvolve(z,h*up)
h=signal.firwin(2*512*32+1,1/32,window=('kaiser',12));worst=(-999,None)
for fs in [44100,48000,96000]:
 for f in [.4,.45,.47,.48,.49,.495,.499,.4999]:
  n=int(fs*.08);a=np.sin(2*np.pi*f*np.arange(n)+.37)*2;x=np.pad(np.column_stack([a,a]),((256,1024),(0,0))).astype('float32');x.tofile(stem+'-in');subprocess.check_output(['/private/tmp/itb-limiter-band-audit-runner',str(fs),'-1','10',stem+'-in',stem+'-out']);y=np.fromfile(stem+'-out',dtype='float32').reshape(-1,3)[:,0];pk=20*np.log10(abs(reconstruct(y,h)).max());rows.append(dict(fs=fs,frequency_fraction=f,peak_dbtp=float(pk)));print(fs,f,round(pk,4),flush=True)
  if pk>worst[0]:worst=(pk,(fs,f))
print('WORST',worst)

out=pathlib.Path(__file__).resolve().parents[1]/"output/limiter-ceiling-fix-20261211/band-edge.json"
out.write_text(json.dumps(rows,indent=2))
assert worst[0] <= -1., worst
# Very close to Nyquist, short reconstruction filters can hide much larger
# peaks. Recheck with enough support to cover the entire short burst.
h=signal.firwin(2*4096*32+1,1/32,window=('kaiser',12))
long=[]
for fs,f in [(fs,f) for fs in [44100,48000,96000] for f in [.4,.45,.47,.48,.49,.495,.499,.4999]]:
 n=int(fs*.08);a=np.sin(2*np.pi*f*np.arange(n)+.37)*2
 x=np.pad(np.column_stack([a,a]),((256,1024),(0,0))).astype('float32');x.tofile(stem+'-in')
 subprocess.check_output(['/private/tmp/itb-limiter-band-audit-runner',str(fs),'-1','10',stem+'-in',stem+'-out'])
 y=np.fromfile(stem+'-out',dtype='float32').reshape(-1,3)[:,0]
 pk=float(20*np.log10(abs(reconstruct(y,h)).max()))
 long.append(dict(fs=fs,frequency_fraction=f,support=4096,peak_dbtp=pk));print(long[-1],flush=True)
(out.parent/'long-reconstruction.json').write_text(json.dumps(long,indent=2))
assert max(r['peak_dbtp'] for r in long)<=-1

assert __import__("hashlib").sha256((out.parents[2]/"src/true_peak.rs").read_bytes()).hexdigest()==json.loads((out.parent/"results.json").read_text())["source_sha256"], "Audit source mismatch"
