
/* Quadrature: signal geometry and explicitly band-limited source spectra. */
(function(root){
 'use strict';
 const rad=Math.PI/180,clamp=(x,a,b)=>Math.max(a,Math.min(b,x));
 const frequency=midi=>440*Math.pow(2,(midi-69)/12);
 const butterQ=Array.from({length:4},(_,k)=>1/(2*Math.cos((2*k+1)*Math.PI/16)));
 function geometry(theta,gamma){
   const t=theta*rad,g=gamma*rad;
   return {a:Math.cos(t),b:Math.cos(g-t),aPerp:-Math.sin(t),bPerp:Math.sin(g-t),separation:Math.abs(Math.sin(g))};
 }
 function bandPlan(requestedCarrier,highestFundamental,sampleRate){
   const ceiling=sampleRate*.185;
   const carrier=clamp(Math.max(requestedCarrier,highestFundamental*4.15),1800,ceiling);
   return {carrier,bandwidth:carrier*.25,cutoff:carrier*.38,
     maxSecondImage:2*carrier+carrier*.25,
     raised:carrier>requestedCarrier+1,limited:highestFundamental>carrier*.25};
 }
 function spectrum(kind,fundamental,bandwidth,brightness){
   const max=Math.max(0,Math.min(64,Math.floor((bandwidth+1e-8)/fundamental)));
   const re=new Float32Array(Math.max(2,max+1)),im=new Float32Array(re.length);
   if(!max)return {real:re,imag:im,partials:0};
   const tilt=2*(1-clamp(brightness,0,1));let sum=0,partials=0;
   for(let n=1;n<=max;n++){
     let a=0;
     if(kind==='sine')a=n===1?1:0;
     else if(kind==='triangle')a=n%2?Math.pow(-1,(n-1)/2)/(n*n):0;
     else if(kind==='square')a=n%2?1/n:0;
     else if(kind==='glass')a=[1,3,5,8,11,15].includes(n)?1/Math.sqrt(n):0;
     else a=(n%2?1:-1)/n;
     a/=Math.pow(n,tilt);im[n]=a;sum+=Math.abs(a);if(a)partials++;
   }
   // L1 normalization bounds the source peak without a nonlinear waveshaper.
   if(sum)for(let n=1;n<im.length;n++)im[n]/=sum;
   return {real:re,imag:im,partials};
 }
 const api={rad,clamp,frequency,butterQ,geometry,bandPlan,spectrum};
 root.QuadratureCore=api;
 if(typeof module!=='undefined'&&module.exports)module.exports=api;
})(typeof globalThis!=='undefined'?globalThis:this);

/* All modulation, multiplication, filtering and oscillation run in native Web Audio. */
(function(root){
 'use strict';
 const C=root.QuadratureCore;
 const defaults={theta:0,gamma:90,carrier:6000,waveA:'triangle',waveB:'saw',brightnessA:.65,brightnessB:.85,levelA:.8,levelB:.8,interval:7,volume:.28,mode:'decode'};
 function smooth(p,v,t,tau=.018){
   // Preserve an in-flight attack or automation ramp when changing its target.
   if(p.cancelAndHoldAtTime)p.cancelAndHoldAtTime(t);
   else{const current=p.value;p.cancelScheduledValues(t);p.setValueAtTime(current,t);}
   p.setTargetAtTime(v,t,tau);
 }
 class QuadratureEngine{
   constructor(context,settings){
     this.context=context;this.settings=Object.assign({},defaults,settings);this.nodes=[];this.voices=new Map();this.retiring=new Set();this.closed=false;
     this.plan=C.bandPlan(this.settings.carrier,C.frequency(48+Math.max(0,this.settings.interval)),context.sampleRate);
     this.master=this.gain(this.settings.volume);
     this.dc=this.track(context.createBiquadFilter());this.dc.type='highpass';this.dc.frequency.value=16;this.dc.Q.value=20*Math.log10(Math.SQRT1_2);
     this.limiter=this.track(context.createDynamicsCompressor());this.limiter.threshold.value=-5;this.limiter.knee.value=4;this.limiter.ratio.value=12;this.limiter.attack.value=.003;this.limiter.release.value=.12;
     this.outputScope=this.analyser(2048);this.master.connect(this.dc);this.dc.connect(this.limiter);this.limiter.connect(this.outputScope);this.outputScope.connect(context.destination);
     this.sourceA=this.gain(0);this.sourceB=this.gain(0);
     this.aScope=this.analyser(1024);this.bScope=this.analyser(1024);this.sourceA.connect(this.aScope);this.sourceB.connect(this.bScope);
     this.carrierCos=this.carrier('cos');this.carrierSin=this.carrier('sin');
     this.bCos=this.gain(0);this.bSin=this.gain(1);this.bReference=this.gain(1);
     this.carrierCos.connect(this.bCos);this.carrierSin.connect(this.bSin);this.bCos.connect(this.bReference);this.bSin.connect(this.bReference);
     // AudioParams sum incoming signals with their intrinsic values; set zero
     // so these two GainNodes are exact multipliers with no dry-signal leak.
     this.modA=this.gain(0);this.modB=this.gain(0);
     this.sourceA.connect(this.modA);this.carrierCos.connect(this.modA.gain);
     this.sourceB.connect(this.modB);this.bReference.connect(this.modB.gain);
     this.encoded=this.gain(1);this.modA.connect(this.encoded);this.modB.connect(this.encoded);
     this.encodedScope=this.analyser(2048);this.encoded.connect(this.encodedScope);
     this.receivers=[this.makeReceiver(),this.makeReceiver()];
     this.decodedScope=this.analyser(2048);this.receivers[0].out.connect(this.decodedScope);
     this.routes={decode:this.gain(1),stereo:this.gain(0),encoded:this.gain(0),sources:this.gain(0)};
     this.receivers[0].out.connect(this.routes.decode);
     this.decodeMerge=this.track(context.createChannelMerger(2));
     this.receivers[0].out.connect(this.decodeMerge,0,0);this.receivers[1].out.connect(this.decodeMerge,0,1);this.decodeMerge.connect(this.routes.stereo);
     this.encoded.connect(this.routes.encoded);
     this.sourceMerge=this.track(context.createChannelMerger(2));this.sourceA.connect(this.sourceMerge,0,0);this.sourceB.connect(this.sourceMerge,0,1);this.sourceMerge.connect(this.routes.sources);
     for(const route of Object.values(this.routes))route.connect(this.master);
     const start=context.currentTime+.01;this.carrierStart=start;
     this.carrierCos.start(start);this.carrierSin.start(start);
     this.apply(this.settings,true);
   }
   track(n){this.nodes.push(n);return n;}
   gain(value){const n=this.track(this.context.createGain());n.gain.value=value;return n;}
   analyser(size){const n=this.track(this.context.createAnalyser());n.fftSize=size;n.smoothingTimeConstant=.75;return n;}
   carrier(type){
     const o=this.track(this.context.createOscillator()),re=new Float32Array(2),im=new Float32Array(2);
     if(type==='cos')re[1]=1;else im[1]=1;
     o.setPeriodicWave(this.context.createPeriodicWave(re,im,{disableNormalization:true}));o.frequency.value=this.plan.carrier;return o;
   }
   makeReceiver(){
     const cosine=this.gain(1),sine=this.gain(0),reference=this.gain(2),multiply=this.gain(0);
     this.carrierCos.connect(cosine);this.carrierSin.connect(sine);cosine.connect(reference);sine.connect(reference);
     this.encoded.connect(multiply);reference.connect(multiply.gain);
     let tail=multiply;const filters=[];
     for(const q of C.butterQ){
       const f=this.track(this.context.createBiquadFilter());f.type='lowpass';f.frequency.value=this.plan.cutoff;
       f.Q.value=20*Math.log10(q);tail.connect(f);tail=f;filters.push(f);
     }
     return {cosine,sine,reference,multiply,filters,out:tail};
   }
   makeVoice(midi){
     const c=this.context,t=c.currentTime+.012;
     const a=c.createOscillator(),b=c.createOscillator(),ga=c.createGain(),gb=c.createGain();
     ga.gain.value=1;gb.gain.value=1;a.connect(ga);b.connect(gb);
     // One identical envelope per branch; multiplication remains in the encoder.
     const ea=c.createGain(),eb=c.createGain();ea.gain.value=0;eb.gain.value=0;
     ea.gain.setValueAtTime(0,t);eb.gain.setValueAtTime(0,t);
     ea.gain.linearRampToValueAtTime(.28,t+.025);eb.gain.linearRampToValueAtTime(.28,t+.025);
     ga.connect(ea);gb.connect(eb);ea.connect(this.sourceA);eb.connect(this.sourceB);
     const v={midi,a,b,ga,gb,ea,eb,stopped:false,start:t};this.setVoice(v,true);a.start(t);b.start(t);return v;
   }
   setVoice(v,immediate){
     const c=this.context,s=this.settings,t=c.currentTime;
     const fa=C.frequency(v.midi),fb=fa*Math.pow(2,s.interval/12);
     if(immediate){v.a.frequency.value=fa;v.b.frequency.value=fb;}else{smooth(v.a.frequency,fa,t);smooth(v.b.frequency,fb,t);}
     const pa=C.spectrum(s.waveA,fa,this.plan.bandwidth,s.brightnessA),pb=C.spectrum(s.waveB,fb,this.plan.bandwidth,s.brightnessB);
     v.a.setPeriodicWave(c.createPeriodicWave(pa.real,pa.imag,{disableNormalization:true}));
     v.b.setPeriodicWave(c.createPeriodicWave(pb.real,pb.imag,{disableNormalization:true}));
     smooth(v.ga.gain,pa.partials?1:0,t);smooth(v.gb.gain,pb.partials?1:0,t);
     v.partialsA=pa.partials;v.partialsB=pb.partials;
   }
   release(v,fast=false){
     if(v.stopped)return;v.stopped=true;const t=this.context.currentTime,d=fast?.035:.25;
     smooth(v.ea.gain,0,t,d/5);smooth(v.eb.gain,0,t,d/5);this.retiring.add(v);
     let ended=0;const clean=()=>{if(++ended<2)return;for(const n of [v.a,v.b,v.ga,v.gb,v.ea,v.eb])n.disconnect();this.retiring.delete(v);};
     v.a.onended=clean;v.b.onended=clean;v.a.stop(t+d+.03);v.b.stop(t+d+.03);
   }
   setNotes(notes,retrigger=false){
     if(this.closed)return;
     const wanted=new Set(notes.slice(-4));
     for(const [m,v] of this.voices)if(retrigger||!wanted.has(m)){this.release(v,retrigger);this.voices.delete(m);}
     const highest=notes.length?Math.max(...notes.map(m=>C.frequency(m+Math.max(0,this.settings.interval)))):C.frequency(48+Math.max(0,this.settings.interval));
     const plan=C.bandPlan(this.settings.carrier,highest,this.context.sampleRate);
     const changed=Math.abs(plan.carrier-this.plan.carrier)>1;this.plan=plan;
     if(changed)this.applyBand();
     for(const m of wanted)if(!this.voices.has(m))this.voices.set(m,this.makeVoice(m));
     if(changed)for(const v of this.voices.values())this.setVoice(v,false);
     this.applyLevels();
   }
   applyBand(){
     const t=this.context.currentTime;
     // Identical automation on both carriers preserves their quarter-cycle relation.
     smooth(this.carrierCos.frequency,this.plan.carrier,t,.04);smooth(this.carrierSin.frequency,this.plan.carrier,t,.04);
     for(const r of this.receivers)for(const f of r.filters)smooth(f.frequency,this.plan.cutoff,t,.04);
   }
   applyLevels(){
     const t=this.context.currentTime,n=Math.sqrt(Math.max(1,this.voices.size));
     smooth(this.sourceA.gain,this.settings.levelA/n,t,.02);smooth(this.sourceB.gain,this.settings.levelB/n,t,.02);
   }
   apply(values,initial=false){
     if(this.closed)return;
     const old=this.settings;this.settings=Object.assign({},old,values);const s=this.settings,t=this.context.currentTime;
     smooth(this.master.gain,s.volume,t,.02);
     const gamma=s.gamma*C.rad; smooth(this.bCos.gain,Math.cos(gamma),t);smooth(this.bSin.gain,Math.sin(gamma),t);
     this.receivers.forEach((r,i)=>{const theta=(s.theta+i*90)*C.rad;smooth(r.cosine.gain,Math.cos(theta),t);smooth(r.sine.gain,Math.sin(theta),t);});
     for(const [name,route] of Object.entries(this.routes))smooth(route.gain,s.mode===name?1:0,t,.018);
     const soundKeys=['waveA','waveB','brightnessA','brightnessB','interval','carrier'];
     if(initial||soundKeys.some(k=>old[k]!==s[k])){
       const notes=Array.from(this.voices.keys());const hi=notes.length?Math.max(...notes.map(m=>C.frequency(m+Math.max(0,s.interval)))):C.frequency(48+Math.max(0,s.interval));
       this.plan=C.bandPlan(s.carrier,hi,this.context.sampleRate);this.applyBand();for(const v of this.voices.values())this.setVoice(v,false);
     }
     this.applyLevels();
   }
   stop(){for(const v of this.voices.values())this.release(v,true);this.voices.clear();}
   async close(){
     if(this.closed)return;this.stop();this.closed=true;
     try{this.carrierCos.stop();this.carrierSin.stop();}catch(e){}
     try{await this.context.close();}catch(e){}
   }
 }
 root.QuadratureEngine=QuadratureEngine;root.QuadratureDefaults=defaults;
})(typeof globalThis!=='undefined'?globalThis:this);
