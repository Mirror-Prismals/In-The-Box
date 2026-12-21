q

#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Quadrature — a self-contained phase-channel synthesizer for Pythonista 3.

Run, tap Start sound, and play the keyboard. No extra packages or internet.
Two live, band-limited source oscillators are multiplied by carrier components
and added into a real mono signal. A phase-selective receiver multiplies that
actual combined signal and low-pass filters it. Separate source, encoded,
mono decoded, and quadrature stereo listening modes are available.

Sources and carrier oscillators render continuously in Web Audio. No looping
PCM samples or Python audio callbacks are used. Matched filters and an explicit
carrier bandwidth plan keep multiplication images out of the recovered audio.
The 135-degree null preset aligns identical A/B sources and preserves fixed
gain through the cancellation.

References:
https://www.analog.com/en/resources/design-notes/2023/11/21/07/11/optimizing-performance-wideband-direct-conversion-receivers.html
https://www.w3.org/TR/webaudio-1.0/
https://omz-software.com/pythonista/docs-3.4/py3/ios/objc_util.html
"""

HTML = r'''<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover"><meta name="color-scheme" content="dark"><title>Quadrature · phase-channel synth</title>
<style>
:root{--bg:#11121b;--panel:#1b1d2b;--dark:#131522;--line:#35384d;--text:#eff0ff;--muted:#aeb3cd;--a:#b6a4ff;--b:#ffc587;--rx:#7ce6d2}*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text);font:15px -apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;-webkit-tap-highlight-color:transparent}button,input,select{font:inherit}button,select{color:var(--text);background:#26293c;border:1px solid var(--line);border-radius:10px;padding:9px 12px;min-height:40px;cursor:pointer}button:active{transform:translateY(1px)}button.active,button[aria-pressed="true"]{color:var(--rx);border-color:var(--rx);background:#25453f}button.primary{background:var(--rx);color:#12322e;border-color:var(--rx);font-weight:750}button:focus-visible,input:focus-visible,summary:focus-visible,select:focus-visible{outline:2px solid var(--rx);outline-offset:3px}button:disabled{opacity:.4}.quiet,.small{color:var(--muted)}.small{font-size:11px;line-height:1.6}.shell{max-width:1060px;margin:auto;padding:23px 18px 218px}header{display:flex;justify-content:space-between;align-items:center;gap:10px;margin-bottom:20px}h1{font-size:33px;letter-spacing:-1.4px;margin:0}h1 span{color:var(--a)}.subtitle{font-size:12px;line-height:1.5;color:var(--muted);margin:7px 0 0}.badge{font-size:10px;letter-spacing:1px;border:1px solid var(--line);border-radius:99px;padding:8px;white-space:nowrap}.transport{display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin-bottom:15px}.transport .status{font-size:12px;color:var(--muted);min-width:130px}.led{display:inline-block;width:7px;height:7px;border-radius:50%;background:#697087;margin-right:6px}.led.on{background:var(--rx)}.main{display:grid;grid-template-columns:1.05fr 1fr;gap:14px}.stack{display:flex;flex-direction:column;gap:14px;min-width:0}.card{border:1px solid var(--line);border-radius:18px;background:var(--panel);padding:17px;min-width:0}.eyebrow{color:var(--muted);font-size:11px;letter-spacing:1.3px;text-transform:uppercase;margin:0 0 13px;font-weight:600}.row{display:flex;align-items:center;justify-content:space-between;gap:10px}.wrap{flex-wrap:wrap}.row .eyebrow{margin:0}.control{margin-bottom:18px}.control:last-child{margin-bottom:0}.control-top{display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:8px}.control label{font-size:13px;font-weight:600}.numeric{display:flex;align-items:center;gap:4px;color:var(--rx);font-size:12px}.numeric input{width:70px;padding:5px;border:1px solid var(--line);border-radius:7px;background:var(--dark);color:var(--rx);font-size:13px;text-align:right;appearance:textfield;-moz-appearance:textfield}.numeric input::-webkit-inner-spin-button{appearance:none}input[type="range"]{width:100%;height:27px;margin:0;accent-color:var(--rx);touch-action:pan-x}.ticks{display:flex;justify-content:space-between;font-size:10px;color:var(--muted)}.description{font-size:12px;line-height:1.6;color:var(--muted);margin:10px 0 0}.divider{border:0;border-top:1px solid var(--line);margin:17px 0}.mode-grid{display:grid;grid-template-columns:1fr 1fr;gap:6px}.mode-grid button{font-size:12px}.mode-note{color:var(--muted);font-size:12px;line-height:1.5;margin:10px 0 0;min-height:35px}.snaps{display:grid;grid-template-columns:repeat(3,1fr);gap:5px;margin-top:9px}.snaps button{min-height:34px;padding:5px;font-size:11px}.dial{width:100%;height:210px;display:block;touch-action:none;background:var(--dark);border-radius:14px}.coefficients{display:grid;grid-template-columns:1fr 1fr;gap:9px;margin-top:11px}.coefficient{background:var(--dark);border-radius:10px;padding:10px 11px}.coefficient strong{display:block;font-size:22px;font-variant-numeric:tabular-nums;margin-top:4px}.coefficient.a strong{color:var(--a)}.coefficient.b strong{color:var(--b)}.coefficient span{color:var(--muted);font-size:11px}.scope-heading{display:flex;justify-content:space-between;color:var(--muted);font-size:11px;margin:15px 0 7px}.scope{width:100%;height:77px;background:var(--dark);border-radius:10px;display:block}.presets{display:grid;grid-template-columns:1fr 1fr;gap:7px}.presets button{text-align:left;padding:11px}.presets strong{display:block;font-size:12px;margin-bottom:3px}.presets small{font-size:10px;color:var(--muted)}.preset-caption{font-size:12px;line-height:1.6;color:var(--rx);margin:12px 0 0}.source-title{font-size:16px;font-weight:750;margin:0;color:var(--a)}.source-title.b{color:var(--b)}.source-frequency{font-size:11px;color:var(--muted)}.select-row{display:flex;align-items:center;gap:9px;margin:13px 0}.select-row label{font-size:12px;color:var(--muted)}.select-row select{flex:1;min-width:0;font-size:12px}.two{display:grid;grid-template-columns:1fr 1fr;gap:12px}.two .control{margin:0}.sources-note{font-size:11px;color:var(--muted);line-height:1.5;margin:10px 0 0}.mini{min-height:32px;padding:5px 9px;font-size:11px}.route{display:grid;grid-template-columns:1fr 1fr;gap:7px;font-size:11px;color:var(--muted)}.route div{background:var(--dark);padding:10px;border-radius:8px}.route b{display:block;color:var(--text);margin-bottom:4px;font-size:12px}.error{display:none;border:1px solid #9b687c;background:#39232d;color:#ffdbdf;padding:11px;border-radius:11px;margin-bottom:12px;font-size:13px}.details{margin-top:14px}.details summary{cursor:pointer;font-size:14px;font-weight:650}.details p,.details li{font-size:13px;line-height:1.65;color:var(--muted)}.details h3{font-size:14px;margin:18px 0 7px}.details a{color:var(--rx)}.formula{background:var(--dark);border-radius:10px;padding:12px;font:12px/1.7 ui-monospace,monospace;color:var(--a);overflow-wrap:anywhere}
.dock{position:fixed;bottom:0;left:0;right:0;z-index:20;border-top:1px solid var(--line);background:#11121bf2;-webkit-backdrop-filter:blur(12px);backdrop-filter:blur(12px);padding:10px max(14px,env(safe-area-inset-right)) calc(10px + env(safe-area-inset-bottom)) max(14px,env(safe-area-inset-left))}.dock-inner{max-width:1024px;margin:auto}.keys-top{display:flex;align-items:center;justify-content:space-between;gap:7px;margin-bottom:8px;font-size:12px}.octave{display:flex;align-items:center;gap:8px}.octave button{min-width:34px;min-height:31px;padding:3px 7px;font-size:17px}.current-note{color:var(--rx);font-weight:600}.keyboard{position:relative;height:100px;touch-action:none;user-select:none;-webkit-user-select:none}.keyboard button{position:absolute;top:0;display:flex;justify-content:center;align-items:flex-end;min-height:0}.white-key{height:100%;color:#4e526a;background:#e8e7f4;border:1px solid #85839c;border-bottom:4px solid #b6b3ca;border-radius:0 0 8px 8px;padding:0 0 9px;font-size:11px}.black-key{z-index:2;height:63%;color:#c6c2e0;background:#302d46;border:1px solid #75708a;border-bottom:4px solid #181528;border-radius:0 0 6px 6px;padding:0 0 7px;font-size:9px}.white-key.down{background:var(--a);border-bottom-color:#7e64cc;color:#24183e}.black-key.down{background:#7e64cc;border-bottom-color:#493477;color:#fff}.keyboard button:active{transform:none}.dock-hint{display:flex;justify-content:space-between;gap:7px;font-size:10px;color:var(--muted);margin-top:6px}@media(max-width:720px){.shell{padding:17px 12px 217px}.main{grid-template-columns:1fr}.card{padding:15px;border-radius:15px}h1{font-size:29px}.badge{font-size:8px}.keyboard{height:92px}.dial{height:186px}.scope{height:65px}.control{margin-bottom:15px}}
</style></head><body>
<div class="shell">
<header><div><h1>Quadra<span>ture.</span></h1><p class="subtitle">Two signals · one waveform · a rotating receiver</p></div><span class="badge">PHASE SYNTH</span></header>
<div class="transport"><button id="start" class="primary">Start sound</button><button id="stop">Stop</button><span class="status" role="status"><span id="led" class="led"></span><span id="status">Tap Start, or play a key.</span></span></div>
<div id="error" class="error" role="alert"></div>
<div class="main"><div class="stack">
<section class="card" aria-label="Receiver"><div class="row"><p class="eyebrow">Turn the receiver</p><button id="scan" class="mini" aria-pressed="false">Auto rotate</button></div>
<canvas id="dial" class="dial" style="margin-top:13px" aria-label="Phase diagram: source A, source B and receiver direction. Drag to rotate. Role also controlled by the receiver phase slider."></canvas>
<div class="control" style="margin:14px 0 0"><div class="control-top"><label for="theta">Receiver phase</label><div class="numeric"><input id="theta-n" type="number" inputmode="decimal" min="0" max="360" step="any" value="0" aria-label="Receiver phase in degrees"><span>°</span></div></div><input id="theta" type="range" min="0" max="360" step="0.1" value="0"><div class="ticks"><span>0°</span><span>90°</span><span>180°</span><span>270°</span><span>360°</span></div></div>
<div class="snaps"><button data-angle="0">0° · A</button><button data-angle="45">45° · A + B</button><button data-angle="90">90° · B</button><button data-angle="135">135° · B − A</button><button data-angle="180">180° · −A</button><button data-angle="270">270° · −B</button></div>
<div class="coefficients"><div class="coefficient a"><span>A in this receiver</span><strong id="coef-a">+100.0%</strong></div><div class="coefficient b"><span>B in this receiver</span><strong id="coef-b">+0.0%</strong></div></div><p class="small" style="margin:9px 0 0">These are signed gains, not probabilities. A minus sign inverts polarity. Button labels assume 90° encoding.</p>
<hr class="divider"><p class="eyebrow">Listen at</p><div class="mode-grid"><button data-mode="decode" class="active" aria-pressed="true">Receiver · mono</button><button data-mode="stereo" aria-pressed="false">Two receivers · stereo</button><button data-mode="encoded" aria-pressed="false">Combined carrier</button><button data-mode="sources" aria-pressed="false">Original A / B</button></div><p id="mode-note" class="mode-note">Hear one phase-sensitive receiver. At 90° encoding, 0° recovers A and 90° recovers B.</p>
</section>
<section class="card" aria-label="Waveform scopes"><p class="eyebrow">Watch the signal</p><div class="scope-heading"><span>Combined mono carrier</span><span id="carrier-info">6.00 kHz</span></div><canvas id="encoded-scope" class="scope" aria-label="Encoded carrier signal waveform"></canvas><div class="scope-heading"><span>First receiver output</span><span id="receiver-meter">silent</span></div><canvas id="decoded-scope" class="scope" aria-label="Demodulated output waveform"></canvas><p class="small" style="margin:11px 0 0">Rotating the receiver changes what it extracts. The combined carrier continues carrying both sources.</p></section>
<section class="card" aria-label="Presets"><p class="eyebrow">Starting points</p><div class="presets"><button data-preset="rooms"><strong>Two rooms</strong><small>A soft root and a bright fifth</small></button><button data-preset="orbit"><strong>Slow orbit</strong><small>Move continuously between timbres</small></button><button data-preset="twins"><strong>Vanishing twins</strong><small>Turn to 135° for a cancellation</small></button><button data-preset="collapsed"><strong>One encoding axis</strong><small>Hear the channels overlap</small></button></div><p id="preset-note" class="preset-caption">Try 0° for source A, then 90° for source B. Sweep through the angles between them.</p></section>
</div><div class="stack">
<section class="card" aria-label="Source A"><div class="row"><h2 class="source-title">Source A</h2><span id="freq-a" class="source-frequency">130.81 Hz</span></div><div class="select-row"><label for="waveA">Wave</label><select id="waveA"><option value="triangle">Triangle</option><option value="sine">Sine</option><option value="saw">Saw</option><option value="square">Square</option><option value="glass">Glass harmonics</option></select></div><div class="two"><div class="control"><div class="control-top"><label for="brightnessA">Brightness</label><span id="brightnessA-value" class="small">65%</span></div><input id="brightnessA" type="range" min="0" max="100" step="1" value="65"></div><div class="control"><div class="control-top"><label for="levelA">Level</label><span id="levelA-value" class="small">80%</span></div><input id="levelA" type="range" min="0" max="100" step="1" value="80"></div></div><p id="partials-a" class="sources-note">Band-limited partials follow the available carrier bandwidth.</p></section>
<section class="card" aria-label="Source B"><div class="row"><h2 class="source-title b">Source B</h2><span id="freq-b" class="source-frequency">196.00 Hz</span></div><div class="select-row"><label for="waveB">Wave</label><select id="waveB"><option value="triangle">Triangle</option><option value="sine">Sine</option><option value="saw" selected>Saw</option><option value="square">Square</option><option value="glass">Glass harmonics</option></select></div><div class="control"><div class="control-top"><label for="interval">Pitch relative to A</label><div class="numeric"><input id="interval-n" type="number" inputmode="decimal" min="-12" max="12" step="any" value="7" aria-label="B pitch offset in semitones"><span>st</span></div></div><input id="interval" type="range" min="-12" max="12" step="0.01" value="7"><div class="ticks"><span>−12</span><span>same pitch</span><span>+12</span></div></div><div class="two"><div class="control"><div class="control-top"><label for="brightnessB">Brightness</label><span id="brightnessB-value" class="small">85%</span></div><input id="brightnessB" type="range" min="0" max="100" step="1" value="85"></div><div class="control"><div class="control-top"><label for="levelB">Level</label><span id="levelB-value" class="small">80%</span></div><input id="levelB" type="range" min="0" max="100" step="1" value="80"></div></div><p id="partials-b" class="sources-note"></p></section>
<section class="card" aria-label="Encoder controls"><p class="eyebrow">Build the shared signal</p><div class="control"><div class="control-top"><label for="gamma">Angle between encoding channels</label><div class="numeric"><input id="gamma-n" type="number" inputmode="decimal" min="0" max="180" step="any" value="90" aria-label="Encoding separation in degrees"><span>°</span></div></div><input id="gamma" type="range" min="0" max="180" step="0.1" value="90"><div class="ticks"><span>same axis</span><span>90° · quadrature</span><span>opposite axis</span></div><p class="description">90° places A and B on perpendicular carrier components. Smaller angles make their projections overlap.</p></div><div class="control"><div class="control-top"><label for="carrier">Carrier frequency</label><div class="numeric"><input id="carrier-n" type="number" inputmode="decimal" min="2000" max="8000" step="any" value="6000" aria-label="Carrier frequency in hertz"><span>Hz</span></div></div><input id="carrier" type="range" min="2000" max="8000" step="10" value="6000"><p id="band-info" class="description"></p></div><div class="two"><div class="control"><div class="control-top"><label for="scanrate">Rotation / second</label><span id="scanrate-value" class="small">0.12</span></div><input id="scanrate" type="range" min="0.02" max="2" step="0.01" value="0.12"></div><div class="control"><div class="control-top"><label for="volume">Output level</label><span id="volume-value" class="small">28%</span></div><input id="volume" type="range" min="0" max="65" step="1" value="28"></div></div></section>
<section class="card" aria-label="Signal path"><p class="eyebrow">Inside the instrument</p><div class="route"><div><b>1 · Make A and B</b>Two live harmonic oscillators per note</div><div><b>2 · Encode</b>Multiply by carrier components and add</div><div><b>3 · One waveform</b>Both channels share this mono signal</div><div><b>4 · Recover</b>Multiply by the receiver and low-pass</div></div></section>
</div></div>
<details class="card details"><summary>How to explore it</summary><h3>Listen through different phases</h3><p>Press <b>Start sound</b>. It holds a C3 so you can hear the controls immediately. In <b>Two rooms</b>, use 0° for A and 90° for B. Intermediate angles combine them. At 180° you hear A with inverted polarity, which normally sounds the same when heard alone.</p><p>The source sounds are multiplied by the two carrier components and combined into one waveform. The receiver multiplies that actual waveform again and filters it to recover a projection. Its output can be described as a signed mixture of the original sounds.</p><h3>Make a sound disappear</h3><p>Choose <b>Vanishing twins</b>. A and B become identical synchronized sounds. At 45° they reinforce. At 135° their contributions cancel in the first receiver. The carrier scope stays active. Try the <b>Combined carrier</b> or <b>Original A / B</b> listening mode to hear that the sources are still running. Fixed gain preserves the null; there is no automatic level compensation.</p><h3>Use two receivers</h3><p><b>Two receivers · stereo</b> puts the selected receiver in the left ear and a receiver 90° further around in the right. With 90° encoding, 0° separates A left and B right. At 90° you get B left and inverted A right. This lets you listen to both projections together.</p><h3>The mathematics</h3><p>With 90° encoding and carrier frequency f, the combined signal is:</p><div class="formula">s(t) = A(t) cos(2πft) + B(t) sin(2πft)</div><p>A receiver at angle θ multiplies this signal by 2[cos(θ)cos(2πft) + sin(θ)sin(2πft)], then removes the high-frequency products with a low-pass filter. Its baseband result is:</p><div class="formula">D(θ) = LPF[A(t) cos(θ) + B(t) sin(θ)]</div><p>When the encoding angle is γ instead of 90°, B's coefficient becomes cos(γ−θ). This is ordinary signal modulation and demodulation. Phase changes what the receiver extracts; it does not create a new set of harmonics by itself. The source spectra, modulation sidebands, and moving controls give the instrument its timbre.</p><h3>Bandwidth and playing</h3><p>The instrument limits oscillator harmonics to one quarter of the carrier frequency. High notes may raise the actual carrier frequency automatically so their fundamentals still fit. The carrier readout shows the actual value. Recovery uses an eighth-order low-pass filter, so recovered audio has its filter delay and a small residual of the high-frequency products.</p><p>The keyboard supports up to four notes. Turn <b>Hold</b> off for normal release behavior. <b>Stop</b> silences voices and rotation; hiding the app also stops them. Changing the twins preset restarts the oscillators together to align their phases. The waveform scopes use the actual encoded and recovered audio signals.</p><p>References: <a href="https://www.analog.com/en/resources/design-notes/2023/11/21/07/11/optimizing-performance-wideband-direct-conversion-receivers.html" target="_blank" rel="noopener">I/Q modulation and demodulation</a> · <a href="https://www.w3.org/TR/webaudio-1.0/" target="_blank" rel="noopener">Web Audio</a>.</p></details>
</div>
<div class="dock"><div class="dock-inner"><div class="keys-top"><div class="octave"><button id="oct-down" aria-label="Lower keyboard octave">−</button><span id="octave-label">C3–C4</span><button id="oct-up" aria-label="Raise keyboard octave">+</button></div><span id="current-note" class="current-note">C3</span><button id="hold" class="mini" aria-pressed="false">Hold off</button></div><div id="keyboard" class="keyboard" role="group" aria-label="Piano keyboard"></div><div class="dock-hint"><span>Drag the phase circle or use its slider.</span><span id="engine-info">Ready</span></div></div></div>
<script>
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

(function(){
 'use strict';
 const $=id=>document.getElementById(id),C=window.QuadratureCore;
 const state=Object.assign({},window.QuadratureDefaults);
 const numerics={theta:[0,360,1],gamma:[0,180,1],carrier:[2000,8000,1],interval:[-12,12,1]};
 const percentages=['brightnessA','brightnessB','levelA','levelB','volume'];
 let engine=null,octave=3,latchedMidi=48,latch=false,scanning=false,scanrate=.12,disposed=false,token=0;
 let lastFrame=0,frame=0,phaseDrag=null;const held=new Map();
 const names=['C','C♯','D','D♯','E','F','F♯','G','G♯','A','A♯','B'];
 const note=m=>names[((m%12)+12)%12]+(Math.floor(m/12)-1);
 const number=n=>Number(n.toFixed(3)).toString();
 const signed=n=>(Math.abs(n)<.0000001?'+':n>=0?'+':'−')+(100*Math.abs(n)).toFixed(1)+'%';
 const modeNotes={decode:'Hear one phase-sensitive receiver. At 90° encoding, 0° recovers A and 90° recovers B.',stereo:'Left: selected receiver. Right: a receiver 90° further around. Both listen to the same encoded waveform.',encoded:'Hear the actual mono carrier signal, before decoding. This is the brighter, ring-modulated sound.',sources:'Source A plays left and source B plays right, before encoding. Receiver controls do not affect this view.'};
 function fail(message){$('error').style.display='block';$('error').textContent=message;}
 function notes(){const ns=Array.from(held.values());if(latch)ns.push(latchedMidi);return Array.from(new Set(ns)).slice(-4);}
 function updateStatus(){
   const running=engine&&engine.context.state==='running';
   $('led').classList.toggle('on',!!running);$('start').textContent=running?'Sound on':'Start sound';
   $('status').textContent=running?(notes().length?'Playing · '+note(latchedMidi):'Ready · play a key'):'Tap Start, or play a key.';
   $('engine-info').textContent=engine?(engine.context.sampleRate/1000).toFixed(1)+' kHz · live oscillators':'Ready';
 }
 async function ensureAudio(){
   try{
     if(disposed)throw Error('This instrument has closed. Run the script again.');
     if(!engine||engine.closed){
       const AC=window.AudioContext||window.webkitAudioContext;if(!AC)throw Error('Web Audio is unavailable in this view. Run the script in Pythonista 3.');
       let c;try{c=new AC({latencyHint:'interactive'});}catch(e){c=new AC();}
       engine=new window.QuadratureEngine(c,state);c.onstatechange=updateStatus;
     }
     if(engine.context.state!=='running')await engine.context.resume();
     if(engine.context.state!=='running')throw Error('Audio is paused by iOS. Tap Start sound again.');
     $('error').style.display='none';updateStatus();return engine;
   }catch(e){fail('Audio: '+e.message);throw e;}
 }
 function renderHold(){
   $('hold').textContent=latch?'Hold on':'Hold off';$('hold').setAttribute('aria-pressed',String(latch));$('current-note').textContent=note(latchedMidi);
 }
 function syncNotes(retrigger=false){
   if(engine&&!engine.closed)engine.setNotes(notes(),retrigger);drawKeys();renderHold();renderReadouts();updateStatus();
 }
 async function start(){const own=++token;try{await ensureAudio();if(own!==token||disposed)return;latch=true;syncNotes();}catch(e){}}
 function stop(){token++;held.clear();latch=false;setScan(false);if(engine)engine.stop();renderHold();drawKeys();updateStatus();}
 function setScan(on){scanning=on;$('scan').setAttribute('aria-pressed',String(on));$('scan').textContent=on?'Stop rotation':'Auto rotate';}
 function renderControls(){
   for(const id of Object.keys(numerics)){$(id).value=state[id];if(document.activeElement!==$(id+'-n'))$(id+'-n').value=number(state[id]);}
   for(const id of percentages){$(id).value=state[id]*100;$(id+'-value').textContent=Math.round(state[id]*100)+'%';}
   $('waveA').value=state.waveA;$('waveB').value=state.waveB;
   document.querySelectorAll('[data-mode]').forEach(b=>{const active=b.dataset.mode===state.mode;b.classList.toggle('active',active);b.setAttribute('aria-pressed',String(active));});
   $('mode-note').textContent=modeNotes[state.mode];
   document.querySelectorAll('[data-angle]').forEach(b=>b.classList.toggle('active',Math.abs(Number(b.dataset.angle)-state.theta)<.05));
 }
 function renderReadouts(){
   const g=C.geometry(state.theta,state.gamma);$('coef-a').textContent=signed(g.a);$('coef-b').textContent=signed(g.b);
   const fa=C.frequency(latchedMidi),fb=fa*Math.pow(2,state.interval/12);
   $('freq-a').textContent=fa.toFixed(2)+' Hz';$('freq-b').textContent=fb.toFixed(2)+' Hz';
   const plan=engine?engine.plan:C.bandPlan(state.carrier,Math.max(fa,fb),48000);
   $('carrier-info').textContent=(plan.carrier/1000).toFixed(2)+' kHz';
   const pa=C.spectrum(state.waveA,fa,plan.bandwidth,state.brightnessA),pb=C.spectrum(state.waveB,fb,plan.bandwidth,state.brightnessB);
   $('partials-a').textContent=pa.partials+' active partial'+(pa.partials===1?'':'s')+' at '+note(latchedMidi)+'.';
   $('partials-b').textContent=pb.partials+' active partial'+(pb.partials===1?'':'s')+' at this pitch.';
   $('band-info').textContent='Source bandwidth '+Math.round(plan.bandwidth)+' Hz · recovery cutoff '+Math.round(plan.cutoff)+' Hz.'+(plan.raised?' Carrier raised to keep high notes in range.':'');
 }
 function set(values,options={}){
   Object.assign(state,values);if(engine&&!engine.closed)engine.apply(values);
   if(options.retrigger&&engine)engine.setNotes(notes(),true);
   if(!options.rotating)renderControls();else{$('theta').value=state.theta;if(document.activeElement!==$('theta-n'))$('theta-n').value=number(state.theta);}
   renderReadouts();drawDial();
 }
 function clearPreset(){document.querySelectorAll('[data-preset]').forEach(b=>b.classList.remove('active'));}
 const common={gamma:90,carrier:6000,levelA:.8,levelB:.8,mode:'decode'};
 const presets={
   rooms:{settings:{...common,theta:0,waveA:'triangle',waveB:'saw',brightnessA:.65,brightnessB:.85,interval:7},text:'0° reveals the soft A sound. 90° reveals the brighter B sound a fifth above. Intermediate angles mix them.'},
   orbit:{settings:{...common,theta:0,waveA:'square',waveB:'glass',brightnessA:.7,brightnessB:1,interval:12},rotate:true,text:'The receiver is turning continuously. Try changing the B pitch or the angle between the encoding channels.'},
   twins:{settings:{...common,theta:45,waveA:'triangle',waveB:'triangle',brightnessA:.8,brightnessB:.8,interval:0},text:'The sources are synchronized twins. Turn to 135°: the first receiver cancels them. The carrier keeps carrying the sound.'},
   collapsed:{settings:{...common,gamma:0,theta:0,waveA:'triangle',waveB:'saw',brightnessA:.65,brightnessB:.85,interval:7},text:'Both sources now use the same encoding direction. The receiver turns the combined A + B up and down. Set encoding back to 90° to separate them.'}
 };
 function preset(name){
   const p=presets[name];if(!p)return;setScan(false);set(p.settings,{retrigger:true});
   $('preset-note').textContent=p.text;document.querySelectorAll('[data-preset]').forEach(b=>b.classList.toggle('active',b.dataset.preset===name));
   if(p.rotate)setScan(true);
 }
 function parameter(id,raw){
   if(raw===''||raw==='-'||raw==='.'||raw.endsWith('.'))return;
   const n=Number(raw),[lo,hi]=numerics[id];if(!Number.isFinite(n)||n<lo||n>hi)return;
   if(id==='theta')setScan(false);clearPreset();set({[id]:n});
 }
 for(const id of Object.keys(numerics)){
   $(id).addEventListener('input',()=>parameter(id,$(id).value));
   $(id+'-n').addEventListener('input',()=>parameter(id,$(id+'-n').value));
   $(id+'-n').addEventListener('change',()=>{const e=$(id+'-n'),[lo,hi]=numerics[id];let v=e.value===''?NaN:Number(e.value);if(!Number.isFinite(v))v=state[id];v=C.clamp(v,lo,hi);e.value=number(v);parameter(id,String(v));});
 }
 for(const id of percentages)$(id).addEventListener('input',()=>{clearPreset();set({[id]:Number($(id).value)/100});});
 for(const id of ['waveA','waveB'])$(id).addEventListener('change',()=>{clearPreset();set({[id]:$(id).value});});
 $('scanrate').addEventListener('input',()=>{scanrate=Number($('scanrate').value);$('scanrate-value').textContent=scanrate.toFixed(2);});
 $('start').addEventListener('click',start);$('stop').addEventListener('click',stop);
 $('scan').addEventListener('click',()=>setScan(!scanning));
 $('hold').addEventListener('click',async()=>{if(latch){latch=false;syncNotes();return;}const own=++token;try{await ensureAudio();if(own!==token||disposed)return;latch=true;syncNotes();}catch(e){}});
 document.querySelectorAll('[data-mode]').forEach(b=>b.addEventListener('click',()=>set({mode:b.dataset.mode})));
 document.querySelectorAll('[data-angle]').forEach(b=>b.addEventListener('click',()=>{setScan(false);set({theta:Number(b.dataset.angle)});}));
 document.querySelectorAll('[data-preset]').forEach(b=>b.addEventListener('click',()=>preset(b.dataset.preset)));

 function buildKeys(){
   const board=$('keyboard');board.innerHTML='';const base=12*(octave+1);
   function key(s,black,left,width){const b=document.createElement('button');b.type='button';b.dataset.midi=base+s;b.className=black?'black-key':'white-key';b.style.left=left+'%';b.style.width=width+'%';b.textContent=note(base+s);b.setAttribute('aria-label','Play '+note(base+s));b.setAttribute('aria-pressed','false');board.appendChild(b);}
   [0,2,4,5,7,9,11,12].forEach((s,i)=>key(s,false,i*12.5,12.5));[[1,1],[3,2],[6,4],[8,5],[10,6]].forEach(([s,b])=>key(s,true,b*12.5-3.7,7.4));
   $('octave-label').textContent='C'+octave+'–C'+(octave+1);$('oct-down').disabled=octave===1;$('oct-up').disabled=octave===4;drawKeys();
 }
 function drawKeys(){const ns=new Set(notes());document.querySelectorAll('#keyboard [data-midi]').forEach(b=>{const on=ns.has(Number(b.dataset.midi));b.classList.toggle('down',on);b.setAttribute('aria-pressed',String(on));});}
 function hit(x,y){const e=document.elementFromPoint(x,y),b=e&&e.closest?e.closest('#keyboard [data-midi]'):null;return b?Number(b.dataset.midi):null;}
 function press(id,midi){if(midi===null)return;held.set(id,midi);latchedMidi=midi;syncNotes();ensureAudio().then(()=>syncNotes()).catch(()=>{});}
 function release(id){held.delete(id);syncNotes();}
 const board=$('keyboard');
 if(window.PointerEvent){
   board.addEventListener('pointerdown',e=>{if(e.pointerType==='mouse'&&e.button!==0)return;e.preventDefault();board.setPointerCapture(e.pointerId);press('p'+e.pointerId,hit(e.clientX,e.clientY));});
   board.addEventListener('pointermove',e=>{if(!board.hasPointerCapture(e.pointerId))return;e.preventDefault();const id='p'+e.pointerId,m=hit(e.clientX,e.clientY);if(m===null)release(id);else if(held.get(id)!==m)press(id,m);});
   for(const name of ['pointerup','pointercancel','lostpointercapture'])board.addEventListener(name,e=>release('p'+e.pointerId));
 }else{
   board.addEventListener('touchstart',e=>{e.preventDefault();for(const t of e.changedTouches)press('t'+t.identifier,hit(t.clientX,t.clientY));},{passive:false});
   board.addEventListener('touchmove',e=>{e.preventDefault();for(const t of e.changedTouches){const id='t'+t.identifier,m=hit(t.clientX,t.clientY);if(m===null)release(id);else if(held.get(id)!==m)press(id,m);}},{passive:false});
   for(const name of ['touchend','touchcancel'])board.addEventListener(name,e=>{e.preventDefault();for(const t of e.changedTouches)release('t'+t.identifier);},{passive:false});
   board.addEventListener('mousedown',e=>{e.preventDefault();press('mouse',hit(e.clientX,e.clientY));});window.addEventListener('mouseup',()=>release('mouse'));
 }
 board.addEventListener('click',e=>{if(e.detail!==0)return;const b=e.target.closest('[data-midi]');if(!b)return;press('accessible',Number(b.dataset.midi));setTimeout(()=>release('accessible'),600);});
 const keyMap={a:0,w:1,s:2,e:3,d:4,f:5,t:6,g:7,y:8,h:9,u:10,j:11,k:12};
 window.addEventListener('keydown',e=>{if(/INPUT|SELECT|TEXTAREA/.test(e.target.tagName)||e.ctrlKey||e.metaKey||e.altKey)return;if(e.code==='Escape'){stop();return;}const k=e.key.toLowerCase();if(keyMap[k]!==undefined&&!e.repeat){e.preventDefault();press('k'+k,12*(octave+1)+keyMap[k]);}});
 window.addEventListener('keyup',e=>{const k=e.key.toLowerCase();if(keyMap[k]!==undefined)release('k'+k);});
 function changeOctave(d){octave=C.clamp(octave+d,1,4);held.clear();buildKeys();syncNotes();}
 $('oct-down').addEventListener('click',()=>changeOctave(-1));$('oct-up').addEventListener('click',()=>changeOctave(1));
 function dragPhase(x,y){const rect=$('dial').getBoundingClientRect();const a=Math.atan2(-(y-rect.top-rect.height/2),x-rect.left-rect.width/2)*180/Math.PI;setScan(false);clearPreset();set({theta:(a+360)%360});}
 const dial=$('dial');
 if(window.PointerEvent){
   dial.addEventListener('pointerdown',e=>{e.preventDefault();phaseDrag=e.pointerId;dial.setPointerCapture(e.pointerId);dragPhase(e.clientX,e.clientY);});
   dial.addEventListener('pointermove',e=>{if(phaseDrag!==e.pointerId)return;e.preventDefault();dragPhase(e.clientX,e.clientY);});
   for(const name of ['pointerup','pointercancel','lostpointercapture'])dial.addEventListener(name,()=>{phaseDrag=null;});
 }else{
   for(const name of ['touchstart','touchmove'])dial.addEventListener(name,e=>{e.preventDefault();const t=e.changedTouches[0];if(t)dragPhase(t.clientX,t.clientY);},{passive:false});
 }
 function canvas(id){const el=$(id),rect=el.getBoundingClientRect(),d=Math.min(window.devicePixelRatio||1,2);const w=Math.max(rect.width,1),h=Math.max(rect.height,1);if(el.width!==Math.round(w*d)||el.height!==Math.round(h*d)){el.width=Math.round(w*d);el.height=Math.round(h*d);}const c=el.getContext('2d');c.setTransform(d,0,0,d,0,0);c.clearRect(0,0,w,h);return{c,w,h};}
 function drawDial(){
   const{c,w,h}=canvas('dial'),x=w/2,y=h/2,r=Math.min(h*.35,w*.34);
   c.strokeStyle='#343b52';c.lineWidth=1;c.beginPath();c.arc(x,y,r,0,2*Math.PI);c.stroke();
   for(let i=0;i<12;i++){const a=i*Math.PI/6;c.beginPath();c.moveTo(x+(r-4)*Math.cos(a),y+(r-4)*Math.sin(a));c.lineTo(x+(r+4)*Math.cos(a),y+(r+4)*Math.sin(a));c.stroke();}
   function axis(degrees,color,length,dashed,label){
     const a=degrees*C.rad,xx=x+length*Math.cos(a),yy=y-length*Math.sin(a);
     c.setLineDash(dashed?[5,4]:[]);c.strokeStyle=color;c.lineWidth=dashed?1.5:2.3;c.beginPath();c.moveTo(x,y);c.lineTo(xx,yy);c.stroke();c.setLineDash([]);
     c.fillStyle=color;c.beginPath();c.arc(xx,yy,3.5,0,Math.PI*2);c.fill();
     if(label){c.font='11px -apple-system,sans-serif';c.textAlign='center';c.fillText(label,x+(length+14)*Math.cos(a),y-(length+14)*Math.sin(a)+4);c.textAlign='left';}
   }
   axis(0,'#b6a4ff',r,false,'A');axis(state.gamma,'#ffc587',r,false,'B');
   if(state.mode==='stereo')axis(state.theta+90,'#559e91',r*.75,true,'');
   axis(state.theta,'#7ce6d2',r*.83,true,'RX');
   c.fillStyle='#aeb3cd';c.font='10px -apple-system,sans-serif';c.fillText('Encoding directions',10,16);
   c.fillStyle='#7ce6d2';c.textAlign='right';c.fillText(state.theta.toFixed(1)+'°',w-10,16);c.textAlign='left';
 }
 const buffers={};
 function drawScope(id,analyser,color){
   const{c,w,h}=canvas(id);c.strokeStyle='#30364c';c.lineWidth=1;c.beginPath();c.moveTo(0,h/2);c.lineTo(w,h/2);c.stroke();
   if(!analyser)return 0;
   const n=analyser.fftSize;if(!buffers[id]||buffers[id].length!==n)buffers[id]=new Float32Array(n);const a=buffers[id];
   if(analyser.getFloatTimeDomainData)analyser.getFloatTimeDomainData(a);else{const b=new Uint8Array(n);analyser.getByteTimeDomainData(b);for(let i=0;i<n;i++)a[i]=(b[i]-128)/128;}
   let sum=0;for(const v of a)sum+=v*v;
   const span=id==='encoded-scope'?Math.min(256,n):n;c.strokeStyle=color;c.lineWidth=1.3;c.beginPath();
   for(let i=0;i<span;i++){const x=i*w/(span-1),y=h/2-a[i]*h*.9;if(i===0)c.moveTo(x,y);else c.lineTo(x,y);}c.stroke();return Math.sqrt(sum/n);
 }
 function drawScopes(){
   drawScope('encoded-scope',engine&&!engine.closed?engine.encodedScope:null,'#b6a4ff');
   const rms=drawScope('decoded-scope',engine&&!engine.closed?engine.decodedScope:null,'#7ce6d2');
   $('receiver-meter').textContent=rms<1e-6?'near silence':(20*Math.log10(rms)).toFixed(1)+' dBFS';
 }
 function animate(t){if(disposed)return;const dt=lastFrame?Math.min((t-lastFrame)/1000,.1):0;lastFrame=t;if(scanning)set({theta:(state.theta+dt*scanrate*360)%360},{rotating:true});if((frame++%2)===0)drawScopes();requestAnimationFrame(animate);}
 async function shutdown(){if(disposed)return;stop();disposed=true;if(engine)await engine.close();}
 document.addEventListener('visibilitychange',()=>{if(document.hidden)stop();});
 window.addEventListener('blur',()=>{held.clear();syncNotes();});window.addEventListener('pagehide',shutdown);
 window.addEventListener('resize',()=>{drawDial();drawScopes();});
 window.addEventListener('error',e=>fail('Interface: '+e.message));window.addEventListener('unhandledrejection',e=>fail('Audio / interface: '+(e.reason&&e.reason.message?e.reason.message:String(e.reason))));
 window.QuadratureApp={start,stop,shutdown,set,preset,setScan,get engine(){return engine;},snapshot(){return{state:{...state},notes:notes(),latch,scanning,plan:engine?engine.plan:null,audioState:engine?engine.context.state:'not started'};}};
 buildKeys();renderControls();renderReadouts();renderHold();drawDial();drawScopes();requestAnimationFrame(animate);
})();

</script></body></html>
'''


def main():
    try:
        import ui
        from objc_util import ObjCClass, ObjCInstance, load_framework, ns, on_main_thread
    except ImportError as exc:
        raise SystemExit(
            'Open Quadrature_Synth.py in the Pythonista 3 iOS app and tap Run. '
            'This launcher uses Pythonista\'s built-in ui and objc_util modules.'
        ) from exc

    class QuadratureView(ui.View):
        def __init__(self):
            super().__init__()
            self.name = 'Quadrature · Phase synth'
            self.background_color = '#10141c'
            self.frame = (0, 0, *ui.get_screen_size())
            self._wk = None
            self._fallback = None
            self._session = None
            self._previous_category = None
            self._previous_options = 0

            # A playback category makes the instrument audible in silent mode.
            # This does not request microphone permission.
            try:
                load_framework('AVFoundation')
                session = ObjCClass('AVAudioSession').sharedInstance()
                self._previous_category = str(session.category())
                self._previous_options = int(session.categoryOptions())
                session.setCategory_withOptions_error_(ns('AVAudioSessionCategoryPlayback'), 1, None)
                session.setActive_error_(True, None)
                self._session = session
            except Exception:
                # Web Audio can still start from the user's button/key gesture.
                pass

            # Explicit WKWebView gives the modern iOS Web Audio implementation.
            # No custom Objective-C class, delegate, callback, or run-loop bridge.
            try:
                load_framework('WebKit')
                config = ObjCClass('WKWebViewConfiguration').alloc().init()
                config.setAllowsInlineMediaPlayback_(True)
                config.setMediaTypesRequiringUserActionForPlayback_(0)
                web = ObjCClass('WKWebView').alloc().initWithFrame_configuration_(
                    ((0, 0), (self.width, self.height)), config)
                web.setAutoresizingMask_(18)  # Flexible width and height.
                web.setOpaque_(False)
                web.setBackgroundColor_(ObjCClass('UIColor').colorWithRed_green_blue_alpha_(
                    16/255, 20/255, 28/255, 1))
                ObjCInstance(self).addSubview_(web)
                self._wk = web
                web.loadHTMLString_baseURL_(ns(HTML), None)
            except Exception as exc:
                # Keep the supported Pythonista WebView available as a fallback.
                if self._wk is not None:
                    self._wk.removeFromSuperview()
                    self._wk = None
                web = ui.WebView(frame=self.bounds, flex='WH')
                web.background_color = '#10141c'
                self.add_subview(web)
                self._fallback = web
                web.load_html(HTML)
                print('Quadrature: using Pythonista WebView fallback:', exc)

        def layout(self):
            web = getattr(self, '_wk', None)
            if web is not None:
                web.setFrame_(((0, 0), (self.width, self.height)))

        def will_close(self):
            if self._wk is not None:
                try:
                    self._wk.evaluateJavaScript_completionHandler_(
                        ns('window.QuadratureApp && window.QuadratureApp.shutdown();'), None)
                    self._wk.loadHTMLString_baseURL_(ns('<html><body></body></html>'), None)
                    self._wk.removeFromSuperview()
                except Exception:
                    pass
            if self._fallback is not None:
                try:
                    self._fallback.eval_js('window.QuadratureApp && window.QuadratureApp.shutdown();')
                    self._fallback.load_html('<html><body></body></html>')
                except Exception:
                    pass
            if self._session is not None:
                try:
                    self._session.setActive_withOptions_error_(False, 1, None)
                    if self._previous_category:
                        self._session.setCategory_withOptions_error_(
                            ns(self._previous_category), self._previous_options, None)
                except Exception:
                    pass

    @on_main_thread
    def present():
        view = QuadratureView()
        view.present('fullscreen', hide_title_bar=False)
        return view

    return present()


if __name__ == '__main__':
    _quadrature_view = main()  # Keep the native container alive for the whole session.