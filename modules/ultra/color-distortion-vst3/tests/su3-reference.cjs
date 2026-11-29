// Independent JavaScript reference from the supplied SU(3) Color Lab prototype.
// Run node tests/su3-reference.cjs from this crate to regenerate su3-golden.csv.
const fs=require('fs');
const TAU=2*Math.PI,SQ3=Math.sqrt(3),clip=(x,a,b)=>Math.max(a,Math.min(b,x));
function sampleCode(x){return clip(Math.round(clip(x,-1,1)*8388608),-8388608,8388607)+8388608;}
function pack(c,k){return (Math.round(clip(c[k],0,1)*255)<<16)|(Math.round(clip(c[k+1],0,1)*255)<<8)|Math.round(clip(c[k+2],0,1)*255);}
class Qutrit {
 constructor(){this.q=new Float64Array(6);this.colors=new Float64Array(6);this.raw=new Float64Array(6);this.reset();}
 reset(){this.q.fill(0);this.q[0]=1;this.stage=0;this.progress=0;this.count=0;this.read();}
 pair(i,j,axis,angle){const q=this.q,c=Math.cos(angle/2),s=Math.sin(angle/2),ar=q[i],ai=q[i+1],br=q[j],bi=q[j+1];
  if(axis==='x'){q[i]=c*ar+s*bi;q[i+1]=c*ai-s*br;q[j]=c*br+s*ai;q[j+1]=c*bi-s*ar;}
  else {q[i]=c*ar-s*br;q[i+1]=c*ai-s*bi;q[j]=s*ar+c*br;q[j+1]=s*ai+c*bi;}}
 diagonal(a,b){const q=this.q;for(let k=0;k<3;k++){const angle=k===0?(a+b/SQ3)/2:k===1?(-a+b/SQ3)/2:-b/SQ3;
  const c=Math.cos(angle),s=Math.sin(angle),re=q[2*k],im=q[2*k+1];q[2*k]=c*re+s*im;q[2*k+1]=c*im-s*re;}}
 norm(){let n=0;for(let i=0;i<6;i++)n+=this.q[i]*this.q[i];return n;}
 read(){const q=this.q,z=this.raw;
  for(let k=0;k<3;k++){const i=2*k,j=2*((k+1)%3),re=q[i],im=q[i+1],br=q[j],bi=q[j+1];
   z[k]=.5*((re+br)**2+(im+bi)**2);z[k+3]=.5*((re-bi)**2+(im+br)**2);}
  for(let k=0;k<6;k+=3){const m=Math.max(z[k],z[k+1],z[k+2]);for(let j=k;j<k+3;j++)this.colors[j]=m>1e-12?clip(z[j]/m,0,1):0;}}
 step(code,p,sr){const c=this.colors,drive=p.drive,f=p.feedback;
  const r=drive*(2*((code>>>16)&255)/255-1)+1.35*f*(2*c[3]-1);
  const g=drive*(2*((code>>>8)&255)/255-1)+1.35*f*(2*c[4]-1);
  const b=drive*(2*(code&255)/255-1)+1.35*f*(2*c[5]-1);
  let rem=4*p.rate/sr;
  while(rem>1e-12){const t=Math.min(rem,1-this.progress),w=TAU*t,m=p.mix,z=p.twist;
   if(this.stage===0){this.pair(0,2,'x',w*(.12+.70*m+.17*r));this.pair(0,2,'y',w*(.04+.35*z+.23*g));}
   else if(this.stage===1){this.pair(2,4,'x',w*(.19+.63*m+.21*g));this.pair(2,4,'y',w*(-.08-.32*z+.21*b));}
   else if(this.stage===2){this.pair(0,4,'x',w*(.07+.53*m+.19*b));this.pair(0,4,'y',w*(.12+.29*z+.21*r));}
   else {this.diagonal(w*(.20+.63*z+.16*(r-g)),w*(.11-.37*z+.17*(b-r)));}
   this.progress+=t;rem-=t;
   if(this.progress>=1-1e-10){this.progress=0;this.stage=(this.stage+1)%4;}}
  if((++this.count&2047)===0){const inv=1/Math.sqrt(this.norm());for(let i=0;i<6;i++)this.q[i]*=inv;}this.read();}
}
let lines=[];
for(const sr of [8000,44100,48000,96000]) for(const scenario of [0,1]) {
 const init={rate:scenario?2000:160,mix:.62,twist:.22,feedback:.42,drive:.28,wet:1,level:.08};
 const cur={...init},e=new Qutrit(),dc=Math.exp(-TAU*18/sr),smooth=1-Math.exp(-1/(.012*sr));
 let prev=[0,0],out=[0,0],env=0;
 for(let i=0;i<4096;i++) {
  const before=[...e.q,...e.colors,e.stage,e.progress,e.count,...['rate','mix','twist','feedback','drive','wet','level'].map(k=>cur[k]),...prev,...out,env];
  const p=i<777?init:{rate:72,mix:.88,twist:-.64,feedback:.89,drive:.16,wet:.37,level:.14};
  for(const k of ['rate','mix','twist','feedback','drive','wet'])cur[k]+=(p[k]-cur[k])*smooth;
  const l=Math.fround(((i*73%1024)-512)/512),r=Math.fround(((i*31%1024)-512)/1024);
  e.step(sampleCode((l+r)*.5),cur,sr);
  const a=pack(e.colors,0),b=pack(e.colors,3);
  const values=[(a-8388608)/8388608,(b-8388608)/8388608];
  for(let k=0;k<2;k++){out[k]=values[k]-prev[k]+dc*out[k];prev[k]=values[k];}
  env+=(1-env)*(1-Math.exp(-1/(.008*sr)));
  cur.level+=(p.level-cur.level)*smooth;
  const audio=out.map((x,k)=>Math.fround(clip(((1-cur.wet)*(k?r:l)+cur.wet*x)*cur.level*env,-.85,.85)));
  if([0,1,17,127,511,1023,2047,4095].includes(i))lines.push([sr,scenario,i,...before,...e.q,...e.colors,...audio].join(','));
 }
}
fs.writeFileSync(__dirname+'/su3-golden.csv',lines.join('\n')+'\n');
