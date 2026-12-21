//! Runs the unmodified production limiter on interleaved float32 audit signals.
#[path = "../src/true_peak.rs"] mod true_peak;
use std::{env,fs,io::Write,time::Instant};
fn main(){
 let args:Vec<_>=env::args().collect();let fs:f32=args[1].parse().unwrap();let ceiling:f32=args[2].parse().unwrap();let release:f32=args[3].parse().unwrap();
 let bytes=fs::read(&args[4]).unwrap();assert_eq!(bytes.len()%8,0);
 let mode=args.get(6).map(String::as_str).unwrap_or("fixed");
 let mut limiter=true_peak::TruePeakLimiter::new(fs);
 limiter.set_timing(args.get(7).and_then(|s|s.parse().ok()).unwrap_or(1.2),args.get(8).and_then(|s|s.parse().ok()).unwrap_or(3.));
 let latency=limiter.latency();let frames=bytes.len()/8;let mut output=Vec::with_capacity(frames*12);
 let start=Instant::now();let mut invalid=0;
 for (i,frame) in bytes.chunks_exact(8).enumerate(){let x=[f32::from_le_bytes(frame[..4].try_into().unwrap()),f32::from_le_bytes(frame[4..].try_into().unwrap())];
  let (enabled,c,r)=match mode{
   "ceiling_step"=>(true,if i<frames/2{0.}else{ceiling},release),
   "enable_step"=>(i>=frames/2,ceiling,release),
   "automation"=>(i%5000>=100,if i%2300<1150{-0.1}else{-18.},if i%1900<950{1.}else{2000.}),
   "bypass"=>(false,ceiling,release),
   _=>(true,ceiling,release)
  };
  if mode=="reset"&&i==frames/2{limiter.reset();}
  let y=limiter.frame(x,enabled,c,r);if !y.iter().all(|v|v.is_finite()){invalid+=1;}
  for v in [y[0],y[1],limiter.gain_reduction_db()]{output.extend_from_slice(&v.to_le_bytes());}
 }
 fs::File::create(&args[5]).unwrap().write_all(&output).unwrap();println!("{{\"frames\":{frames},\"latency\":{latency},\"invalid\":{invalid},\"elapsed_s\":{}}}",start.elapsed().as_secs_f64());
}
