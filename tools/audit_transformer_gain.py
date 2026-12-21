"""Independent RMS/K-weighted evaluation of transformer gain matching."""
import numpy as np
from scipy import signal
import pathlib,tempfile,subprocess,json
root=pathlib.Path(__file__).resolve().parents[1];out=root/'output/transformer-autogain-20261211';out.mkdir(parents=True,exist_ok=True)
runner='/private/tmp/itb-transformer-gain-runner';rng=np.random.default_rng(591)
def sos(fs):
 k=np.tan(np.pi*1681.974450955533/fs);q=.7071752369554196;v=10**(3.999843853973347/20);vb=v**.4996667741545416;d=1+k/q+k*k
 first=[(v+vb*k/q+k*k)/d,2*(k*k-v)/d,(v-vb*k/q+k*k)/d,1,2*(k*k-1)/d,(1-k/q+k*k)/d]
 k=np.tan(np.pi*38.13547087602444/fs);q=.5003270373238773;d=1+k/q+k*k
 return np.array([first,[1,-2,1,1,2*(k*k-1)/d,(1-k/q+k*k)/d]])
rows=[]
with tempfile.TemporaryDirectory() as tmp:
 p=pathlib.Path(tmp)
 for fs in [48000]:
  n=fs*3;t=np.arange(n)/fs;profiles={'bass':.35*np.sin(2*np.pi*45*t)+.025*np.sin(2*np.pi*1000*t)+.01*np.sin(2*np.pi*5000*t),'mid':.2*np.sin(2*np.pi*1000*t),'noise':rng.normal(0,.12,n)}
  for name,a in profiles.items():
   x=np.column_stack([a,-.7*a]).astype('float32');x.tofile(p/'in');dryk=signal.sosfilt(sos(fs),x,axis=0)[-fs:];dry=x[-fs:]
   for drive in [6,18,30]:
    for tone in [0.,.5,1.]:
     for mode in ['rms','weighted']:
      m=json.loads(subprocess.check_output([runner,str(fs),str(drive),str(tone),mode,str(p/'in'),str(p/'out')]));y=np.fromfile(p/'out',dtype='float32').reshape(-1,2);wetk=signal.sosfilt(sos(fs),y,axis=0)[-fs:];wet=y[-fs:]
      rows.append(dict(signal=name,fs=fs,drive_db=drive,tone=tone,mode=mode,rms_error_db=float(10*np.log10(np.mean(wet*wet)/np.mean(dry*dry))),weighted_error_db=float(10*np.log10(np.mean(wetk*wetk)/np.mean(dryk*dryk)))))
(out/'isolated-results.json').write_text(json.dumps(rows,indent=2));print('worst RMS matcher weighted error:',max(rows,key=lambda r:abs(r['weighted_error_db']) if r['mode']=='rms' else -1));print('worst weighted matcher:',max(rows,key=lambda r:abs(r['weighted_error_db']) if r['mode']=='weighted' else -1))
