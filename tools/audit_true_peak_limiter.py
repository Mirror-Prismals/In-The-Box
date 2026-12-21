"""Independent numerical audit of unmodified src/true_peak.rs. Requires NumPy/SciPy."""
import numpy as np
from scipy import signal
import subprocess, tempfile, pathlib, json, hashlib
ROOT=pathlib.Path(__file__).resolve().parents[1]
OUT=ROOT/'output/limiter-ceiling-fix-20261211';OUT.mkdir(parents=True,exist_ok=True)
RUN='/private/tmp/itb-limiter-main-audit-runner'
source_hash=hashlib.sha256((ROOT/'src/true_peak.rs').read_bytes()).hexdigest()
subprocess.run(['rustc','--edition=2021','-O',str(ROOT/'tools/limiter_audit_runner.rs'),'-o',RUN],check=True)
tmp=tempfile.TemporaryDirectory();td=pathlib.Path(tmp.name)
def run(x,fs=48000,c=-1,r=80,mode='fixed'):
    np.asarray(x,dtype='<f4').tofile(td/'in')
    m=json.loads(subprocess.check_output([RUN,str(fs),str(c),str(r),str(td/'in'),str(td/'out'),mode]))
    y=np.fromfile(td/'out',dtype='<f4').reshape(-1,3)
    return y,m
filters={}
def peak(y,up=16,support=128):
    key=(up,support)
    if key not in filters:filters[key]=signal.firwin(2*support*up+1,1/up,window=('kaiser',12))
    z=np.zeros((len(y)*up,y.shape[1]),dtype=np.float64);z[::up]=y
    return float(np.max(np.abs(signal.fftconvolve(z,filters[key][:,None]*up,axes=0))))
def db(x):return float(20*np.log10(max(x,1e-30)))
rng=np.random.default_rng(2050);cases=[];worst=None
for fs in [44100,48000,96000,192000]:
 n=int(fs*.18);t=np.arange(n)/fs
 base={
 'white':rng.normal(size=(n,2)),
 'quarter_rate':np.column_stack([np.cos(2*np.pi*.25*np.arange(n)+np.pi/4)]*2),
 'near_nyquist':np.column_stack([np.sin(2*np.pi*.49*np.arange(n)+.37)]*2),
 'chirp':np.column_stack([signal.chirp(t,30,t[-1],fs*.49)]*2),
 'square':np.column_stack([signal.square(2*np.pi*113*t)]*2),
 'multitone':np.column_stack([sum(np.sin(2*np.pi*f*t+p) for f,p in zip([37,101,997,3711,fs*.43],[.1,.4,.8,1.9,2.1]))]*2),
 'dc_step':np.column_stack([np.where(t<.09,1.,-1.)]*2),
 'impulses':np.zeros((n,2)),
 'bass_transients':np.column_stack([np.sin(2*np.pi*41*t),.3*np.sin(2*np.pi*1777*t)])}
 base['impulses'][np.arange(0,n,257),0]=1;base['impulses'][np.arange(19,n,431),1]=-1
 base['bass_transients'][np.arange(0,n,701),1]+=4
 for name,x in base.items():
  x=x/max(np.max(np.abs(x)),1e-20)
  for c,r,drive in [(-1,10,3),(-1,80,12),(-6,500,6),(-18,10,24),(0,80,6)]:
   inp=np.pad(x*10**((c+drive)/20),((256,int(fs*.025)),(0,0)))
   y,m=run(inp,fs,c,r);pk=peak(y[:,:2]);over=db(pk)-c
   row=dict(signal=name,fs=fs,ceiling_db=c,release_ms=r,drive_db=drive,peak_dbtp=db(pk),overshoot_db=over,invalid=m['invalid'],max_gr_db=float(y[:,2].max()))
   cases.append(row)
   if worst is None or over>worst[0]:worst=(over,inp.copy(),y.copy(),row)
print('static',len(cases),'worst',worst[3],flush=True)
refine=[]
for up,support in [(32,128),(64,256),(128,512)]:refine.append(dict(up=up,support=support,peak_dbtp=db(peak(worst[2][:,:2],up,support))))
# Stereo linkage, channel permutation, silence and exact no-processing identity.
checks={};fs=48000;n=48000;t=np.arange(n)/fs
x=rng.normal(0,.7,(n,2)).astype(np.float32);x[1000,0]=8
z,m=run(x);sw,_=run(x[:,::-1]);checks['channel_swap_exact']=bool(np.array_equal(z[:,:2][:,::-1],sw[:,:2]))
lat=m['latency'];delayed=np.pad(x,((lat,0),(0,0)))[:n]
checks['linked_gain_cross_product_max']=float(np.max(np.abs(z[:,0].astype(float)*delayed[:,1]-z[:,1].astype(float)*delayed[:,0])))
for ratio in [1.,.23,-.7,0.]:
 a=np.column_stack([x[:,0],ratio*x[:,0]]);b,_=run(a)
 checks['pan_ratio_'+str(ratio)+'_max_error']=float(np.max(np.abs(b[:,1]-ratio*b[:,0])))
a=(rng.normal(size=(n,2))*.01).astype(np.float32);b,m=run(a);checks['below_ceiling_bit_exact']=bool(np.array_equal(b[m['latency']:,:2],a[:-m['latency']]))
b,m=run(a,mode='bypass');checks['bypass_bit_exact']=bool(np.array_equal(b[m['latency']:,:2],a[:-m['latency']]))
# Settled sine residual includes harmonics and gain modulation; fit fundamental rather than relying on FFT bins.
dist=[]
for f in [31.25,100,1000,10000]:
 for r in [10,80,500]:
  for drive in [1,3,6,12]:
   a=np.sin(2*np.pi*f*t)*10**((-1+drive)/20);b,m=run(np.column_stack([a,a]),r=r)
   sl=slice(n//2,n);tt=t[sl];v=b[sl,0].astype(float)
   design=np.column_stack([np.sin(2*np.pi*f*tt),np.cos(2*np.pi*f*tt),np.ones(len(tt))]);coef=np.linalg.lstsq(design,v,rcond=None)[0]
   residual=v-design@coef;fund=np.hypot(*coef[:2])/np.sqrt(2)
   dist.append(dict(hz=f,release_ms=r,drive_db=drive,mean_gr_db=float(b[sl,2].mean()),residual_db=db(np.sqrt(np.mean(residual**2))/fund),dc=float(coef[2])))
print('stereo',checks,'distortion done',flush=True)
# Parameter transitions are explicitly separate from steady-ceiling guarantees.
trans=[]
for mode in ['ceiling_step','enable_step','automation','reset']:
 a=np.column_stack([np.cos(2*np.pi*1000*t)]*2)*.9;b,m=run(a,c=-18,mode=mode)
 half=n//2;segment=b[half:,:2];pk=db(peak(segment));idx=np.flatnonzero(np.max(np.abs(segment),axis=1)>10**(-18/20))
 trans.append(dict(mode=mode,invalid=m['invalid'],post_mid_peak_dbtp=pk,last_sample_above_new_ceiling_ms=float(idx[-1]/fs*1000) if len(idx) else None,max_abs=float(np.max(np.abs(b[:,:2])))))
# Corrupt samples, very large finite samples, long silence drain, range extremes.
stability=[]
for rate in [8000,32000,48000,384000,768000]:
 a=rng.normal(0,4,(int(rate*.12),2)).astype(np.float32);a[17]=[np.nan,np.inf];a[19]=[-np.inf,1e10]
 a=np.pad(a,((0,int(rate*.15)),(0,0)));b,m=run(a,rate,r=1)
 stability.append(dict(fs=rate,invalid=m['invalid'],max_abs=float(np.max(np.abs(b[:,:2]))),silent_tail_max=float(np.max(np.abs(b[-max(1,int(rate*.01)):,:2])))))
result=dict(source_sha256=source_hash,measurement='Independent SciPy polyphase Kaiser sinc, 16x, 128 input-sample support each side; worst refined to 128x/512.',static=cases,worst_refinement=refine,stereo=checks,distortion=dist,transitions=trans,stability=stability)
(OUT/'results.json').write_text(json.dumps(result,indent=2))
print(json.dumps(dict(worst=worst[3],refinement=refine,transitions=trans,stability=stability),indent=2))

assert hashlib.sha256((ROOT/"src/true_peak.rs").read_bytes()).hexdigest()==source_hash, "Source changed during audit"
assert max(c["overshoot_db"] for c in cases)<=0., "Fixed ceiling overshoot"
assert all(c["invalid"]==0 for c in cases+stability+trans)
assert checks["channel_swap_exact"] and checks["below_ceiling_bit_exact"] and checks["bypass_bit_exact"]
