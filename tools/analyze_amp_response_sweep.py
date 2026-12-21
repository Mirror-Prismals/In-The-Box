"""Read-only spectral/MIR comparison of the current Tight/Loose amp settings."""
import numpy as np
from scipy import signal
import pathlib,tempfile,subprocess,json,csv,hashlib
root=pathlib.Path(__file__).resolve().parents[1];out=root/'output/amp-sweep-20261211';out.mkdir(parents=True,exist_ok=True)
runner='/private/tmp/itb-amp-sweep-runner';subprocess.run(['rustc','--edition=2021','-O',str(root/'tools/amp_sweep_runner.rs'),'-o',runner],check=True)
fs=48000;freqs=np.geomspace(20,20000,25);sweep_s=12.;t=np.arange(int(fs*sweep_s))/fs
sweep=signal.chirp(t,20,sweep_s,20000,method='logarithmic');sweep*=np.minimum(1,t/.02)*np.minimum(1,(sweep_s-t)/.02)
# Stepped tones provide settled fundamental/phase/harmonic measurements alongside the continuous sweep.
tone_s=2.;tone_n=int(fs*tone_s);tt=np.arange(tone_n)/fs
x=np.concatenate([np.zeros(fs//2),sweep,np.zeros(fs//2),*[np.sin(2*np.pi*f*tt) for f in freqs]])
sweep_slice=slice(fs//2,fs//2+len(sweep));tone_start=fs+len(sweep);rows=[];spectra=[]
def db(v):return float(20*np.log10(max(float(v),1e-30)))
def features(a):
 f,_,z=signal.stft(a,fs,nperseg=2048,noverlap=1536,boundary=None);p=abs(z)**2;m=np.sqrt(p);valid=p.sum(axis=0)>p.sum(axis=0).max()*1e-7
 centroid=(f[:,None]*m).sum(axis=0)/np.maximum(m.sum(axis=0),1e-30)
 roll=f[np.argmax(np.cumsum(p,axis=0)>=.85*p.sum(axis=0),axis=0)]
 flat=np.exp(np.mean(np.log(np.maximum(p,1e-30)),axis=0))/np.maximum(p.mean(axis=0),1e-30)
 mel=lambda f:2595*np.log10(1+f/700);edges=np.linspace(mel(20),mel(20000),34);ff=mel(f);bank=np.array([np.maximum(0,np.minimum((ff-edges[i])/(edges[i+1]-edges[i]),(edges[i+2]-ff)/(edges[i+2]-edges[i+1]))) for i in range(32)])
 return dict(centroid=centroid[valid],rolloff=roll[valid],flatness=flat[valid],mel=bank@p[:,valid])
with tempfile.TemporaryDirectory() as tmp:
 tmp=pathlib.Path(tmp)
 for config in [0,1]:
  for gain in [12,30]:
   for level in [.03,.25,.9]:
    (x*level).astype('float32').tofile(tmp/'in');captures=[]
    for mode in ['tight','loose']:
     subprocess.check_output([runner,str(config),mode,str(gain),str(fs),str(tmp/'in'),str(tmp/'out')]);captures.append(np.fromfile(tmp/'out',dtype='float32').astype(float))
    a,b=[y[sweep_slice] for y in captures];pa=np.mean(a*a);pb=np.mean(b*b);g=np.sqrt(pa/pb);res=a-g*b
    fa,fb=features(a),features(g*b);floor=max(fa['mel'].max(),fb['mel'].max())*1e-10
    row=dict(config='AB'[config],gain_db=gain,input_peak=level,sweep_bit_identical=bool(np.array_equal(a,b)),rms_change_db=db(np.sqrt(pb/pa)),matched_residual_db=db(np.sqrt(np.mean(res*res)/pa)),correlation=float(np.corrcoef(a,b)[0,1]),log_mel_rms_difference_db=float(np.sqrt(np.mean((10*np.log10(np.maximum(fa['mel'],floor))-10*np.log10(np.maximum(fb['mel'],floor)))**2))),mean_centroid_change_hz=float(np.mean(fb['centroid']-fa['centroid'])),mean_rolloff_change_hz=float(np.mean(fb['rolloff']-fa['rolloff'])),mean_flatness_change=float(np.mean(fb['flatness']-fa['flatness'])))
    tone_rows=[]
    for j,f in enumerate(freqs):
     offset=tone_start+j*tone_n;start=offset+int(fs*1.5);end=offset+tone_n;u=np.arange(start-offset,end-offset)/fs
     harmonics=[h for h in range(1,9) if h*f<fs*.49];design=np.column_stack([v for h in harmonics for v in [np.sin(2*np.pi*f*h*u),np.cos(2*np.pi*f*h*u)]]+[np.ones(len(u)),u-u.mean()]);amps=[];phases=[];thds=[]
     for y in captures:
      c=np.linalg.lstsq(design,y[start:end],rcond=None)[0];h=np.hypot(c[0:2*len(harmonics):2],c[1:2*len(harmonics):2]);amps.append(h[0]);phases.append(np.arctan2(c[1],c[0]));thds.append(float(np.linalg.norm(h[1:])/max(h[0],1e-30)))
     phase=float(np.rad2deg(np.angle(np.exp(1j*(phases[1]-phases[0])))))
     tr=dict(config='AB'[config],gain_db=gain,input_peak=level,hz=float(f),gain_difference_db=db(amps[1]/amps[0]),phase_difference_degrees=phase,tight_thd_percent=thds[0]*100,loose_thd_percent=thds[1]*100)
     tone_rows.append(tr);spectra.append(tr)
    row.update(max_abs_frequency_response_difference_db=max(abs(r['gain_difference_db']) for r in tone_rows),max_abs_phase_difference_degrees=max(abs(r['phase_difference_degrees']) for r in tone_rows),max_thd_difference_percentage_points=max(abs(r['loose_thd_percent']-r['tight_thd_percent']) for r in tone_rows))
    rows.append(row);print(json.dumps(row),flush=True)
result=dict(source_sha256=hashlib.sha256((root/'src/class_d.rs').read_bytes()).hexdigest(),sample_rate=fs,sweep=dict(start_hz=20,end_hz=20000,duration_s=12,kind='logarithmic'),measurement='Amp engine isolated; Auto Gain, clipper and limiter excluded; flat tone and full wet.',comparisons=rows,stepped_tones=spectra)
(out/'results.json').write_text(json.dumps(result,indent=2))
with (out/'summary.csv').open('w') as f:w=csv.DictWriter(f,fieldnames=rows[0]);w.writeheader();w.writerows(rows)
with (out/'frequency-response.csv').open('w') as f:w=csv.DictWriter(f,fieldnames=spectra[0]);w.writeheader();w.writerows(spectra)
try:
 import matplotlib;matplotlib.use('Agg');import matplotlib.pyplot as plt
 fig,axes=plt.subplots(2,1,figsize=(9,6),sharex=True)
 for config,color in [('A','#5c7cfa'),('B','#ed5d44')]:
  r=[r for r in spectra if r['config']==config and r['gain_db']==12 and r['input_peak']==.25]
  axes[0].semilogx([v['hz'] for v in r],[v['gain_difference_db'] for v in r],label='Config '+config,color=color)
  axes[1].semilogx([v['hz'] for v in r],[v['phase_difference_degrees'] for v in r],color=color)
 axes[0].set(ylabel='Loose − Tight (dB)',ylim=(-.05,.05),title='Current amp response: Tight vs Loose (48 kHz, gain 12 dB, peak 0.25)');axes[0].legend()
 axes[1].set(xlabel='Frequency (Hz)',ylabel='Phase difference (degrees)',ylim=(-.1,.1))
 for ax in axes:ax.axhline(0,color='gray',lw=.5);ax.grid(True,alpha=.25)
 fig.tight_layout();fig.savefig(out/'response-comparison.png',dpi=160)
except ImportError:pass
