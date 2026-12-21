"""Deterministic synthetic music comparison, with common gain and aligned timing."""
import numpy as np
from scipy import signal
from scipy.io import wavfile
import pathlib,tempfile,subprocess,json
root=pathlib.Path(__file__).resolve().parents[1];out=root/'output/soft-clipper-quality-20261211';fs=48000;n=fs*8;t=np.arange(n)/fs;rng=np.random.default_rng(761)
x=np.zeros((n,2));notes=[110,110,164.8138,130.8128,146.8324,110,196,164.8138]
for beat in range(32):
 start=int(beat*.25*fs);length=min(int(.23*fs),n-start);u=np.arange(length)/fs;f=notes[beat%8];env=(1-np.exp(-u*300))*np.exp(-u*9)
 bass=sum(np.sin(2*np.pi*f*k*u)/k**1.5 for k in range(1,10))*env*.65
 x[start:start+length]+=bass[:,None]*np.array([1.,.94])
for beat in range(16):
 start=int(beat*.5*fs);length=min(int(.4*fs),n-start);u=np.arange(length)/fs
 kick=np.sin(2*np.pi*(48*u+55*.025*(1-np.exp(-u/.025))))*np.exp(-u*18)*.85
 x[start:start+length]+=kick[:,None]
 if beat%2:
  snare=signal.lfilter([.5,.5],[1],rng.normal(size=length))*np.exp(-u*30)*.55
  x[start:start+length]+=snare[:,None]*np.array([.92,1.])
for beat in range(64):
 start=int(beat*.125*fs);length=min(int(.09*fs),n-start);u=np.arange(length)/fs;noise=rng.normal(size=length);hat=signal.lfilter([1,-1],[1],noise)*np.exp(-u*65)*.07
 x[start:start+length]+=hat[:,None]*np.array([1.,.7] if beat%2 else [.7,1.])
x*=2.4;rendered={}
with tempfile.TemporaryDirectory() as tmp:
 p=pathlib.Path(tmp);np.pad(x,((0,1024),(0,0))).astype('float32').tofile(p/'in')
 for mode in ['old','new']:
  meta=json.loads(subprocess.check_output(['/private/tmp/itb-softclip-audit-runner',str(fs),mode,str(p/'in'),str(p/'out'),'.9','.1','1']))
  rendered[mode]=np.fromfile(p/'out',dtype='float32').reshape(-1,2)[meta['latency']:meta['latency']+n]
gain=.9/max(float(abs(v).max()) for v in rendered.values())
for mode,name in [('old','A-original.wav'),('new','B-oversampled.wav')]:wavfile.write(out/name,fs,np.round(rendered[mode]*gain*32767).astype('int16'))
(out/'ab-metadata.json').write_text(json.dumps(dict(synthetic=True,sample_rate=fs,duration_s=8,common_output_gain=gain,individually_normalized=False,settings=dict(threshold=.9,softness=.1,ceiling=1)),indent=2))
print('Saved aligned synthetic A/B clips with common gain.')
