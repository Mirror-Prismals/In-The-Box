"""Compare production 8x soft clipping with the old curve and a 64x reference."""
import numpy as np
from scipy import signal
import subprocess,tempfile,pathlib,json,hashlib
root=pathlib.Path(__file__).resolve().parents[1];out=root/'output/soft-clipper-quality-20261211';out.mkdir(parents=True,exist_ok=True)
runner='/private/tmp/itb-softclip-audit-runner';subprocess.run(['rustc','--edition=2021','-O',str(root/'tools/soft_clipper_audit_runner.rs'),'-o',runner],check=True)
tmp=tempfile.TemporaryDirectory();p=pathlib.Path(tmp.name)
def run(x,fs,mode,settings=(.9,.1,1.),tail=False):
 x=np.pad(np.asarray(x,dtype='float32'),((0,2048),(0,0)));x.tofile(p/'in')
 meta=json.loads(subprocess.check_output([runner,str(fs),mode,str(p/'in'),str(p/'out'),*[str(v) for v in settings]]));y=np.fromfile(p/'out',dtype='float32').reshape(-1,2)
 return y if tail else y[meta['latency']:meta['latency']+len(x)-2048],meta

def curve(x,s):
 c=s[2];t=min(s[0],c);o=np.maximum(abs(x)-t,0);return np.where(o>0,np.sign(x)*(t+(c-t)*o/(s[1]+o)),x)
def magnitude(x,f,fs):
 n=len(x);return float(abs(2*np.mean(x*np.exp(-2j*np.pi*f*np.arange(n)/fs))))
def peak(x,up=64):
 h=signal.firwin(2*1024*up+1,1/up,window=('kaiser',12));z=np.zeros(len(x)*up);z[::up]=x;return float(abs(signal.fftconvolve(z,h*up)).max())
def db(x):return float(20*np.log10(max(x,1e-30)))
rows=[]
for fs in [44100,48000,96000]:
 n=fs//4;t=np.arange(n)/fs
 for f in [997,7500,13000,19000]:
  for amp in [1.2,2.,4.]:
   a=amp*np.sin(2*np.pi*f*t);x=np.column_stack([a,-a]);old,_=run(x,fs,'old');new,meta=run(x,fs,'new')
   up=64;h=signal.firwin(2*128*up+1,1/up,window=('kaiser',12));ref=signal.resample_poly(curve(signal.resample_poly(a,up,1,window=h),(.9,.1,1.)),1,up,window=h)
   sl=slice(n//4,n*3//4);o=old[sl,0];y=new[sl,0];r=ref[sl];den=np.sqrt(np.mean(r*r));err_old=np.sqrt(np.mean((o-r)**2));err_new=np.sqrt(np.mean((y-r)**2))
   alias=abs((3*f+fs/2)%fs-fs/2)
   row=dict(fs=fs,hz=f,amplitude=amp,reference_error_old_db=db(err_old/den),reference_error_new_db=db(err_new/den),reference_error_improvement_db=db(err_old/max(err_new,1e-30)),third_fold_hz=alias,old_third_fold_db=db(magnitude(o,alias,fs)),new_third_fold_db=db(magnitude(y,alias,fs)),stereo_error=float(abs(new[:,0]+new[:,1]).max()),invalid=meta['invalid']);rows.append(row)
print('13k at48k',*[r for r in rows if r['fs']==48000 and r['hz']==13000],sep='\n',flush=True)
checks=[];rng=np.random.default_rng(5119)
for fs in [44100,48000,96000,192000]:
 for settings in [(.9,.1,1.),(.5,.001,1.),(.1,1.,.5)]:
  n=int(fs*.15);t=np.arange(n)/fs
  for name,x in [('noise',rng.normal(0,2,(n,2))),('bright',np.column_stack([2*np.sin(2*np.pi*fs*.49*t)]*2)),('bass',np.column_stack([4*np.sin(2*np.pi*41*t)]*2))]:
   y,m=run(x,fs,'limited',settings,tail=True);pk=db(peak(y[:,0]));checks.append(dict(fs=fs,settings=settings,signal=name,peak_dbtp=pk,invalid=m['invalid']))
flat=[]
for fs in [44100,48000,96000]:
 for f in [100,1000,10000,18000,20000]:
  t=np.arange(fs)/fs;a=.01*np.sin(2*np.pi*f*t);y,_=run(np.column_stack([a,a]),fs,'new');sl=slice(fs//4,fs*3//4);flat.append(dict(fs=fs,hz=f,gain_db=db(magnitude(y[sl,0],f,fs)/.01)))
result=dict(source_sha256=hashlib.sha256((root/'src/soft_clipper.rs').read_bytes()).hexdigest(),aliasing=rows,combined_limiter=checks,linear_response=flat,latency_samples=run(np.zeros((1,2)),48000,'new')[1]['latency'])
(out/'results.json').write_text(json.dumps(result,indent=2))
print('Limiter worst',max(checks,key=lambda r:r['peak_dbtp']));print('Flatness',flat)
assert all(r['invalid']==0 and r['stereo_error']<1e-6 for r in rows)
assert max(r['peak_dbtp'] for r in checks)<=-1
for r in rows:
 if r['fs']==48000 and r['hz']==13000:assert r['old_third_fold_db']-r['new_third_fold_db']>30,r
