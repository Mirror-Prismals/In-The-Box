#[path="../src/soft_clipper.rs"]mod soft_clipper;
#[path="../src/true_peak.rs"]mod true_peak;
use std::{env,fs,time::Instant};
fn main(){
 let a:Vec<_>=env::args().collect();let rate:f32=a[1].parse().unwrap();let mode=&a[2];let input=fs::read(&a[3]).unwrap();let settings=std::array::from_fn(|i|a[5+i].parse::<f32>().unwrap());
 let mut clipper=soft_clipper::SoftClipper::default();let mut limiter=true_peak::TruePeakLimiter::new(rate);
 limiter.set_timing(a.get(8).and_then(|v|v.parse().ok()).unwrap_or(1.2),a.get(9).and_then(|v|v.parse().ok()).unwrap_or(3.));
 let mut out=Vec::with_capacity(input.len());let mut invalid=0;let start=Instant::now();
 for frame in input.chunks_exact(8){let x=std::array::from_fn(|i|f32::from_le_bytes(frame[i*4..i*4+4].try_into().unwrap()));
 let y=if mode=="old"{x.map(|v|soft_clipper::transfer(v,settings))}else{let y=clipper.frame(x,settings,if mode=="dry"{0.}else{1.});if mode=="limited"{limiter.frame(y,true,-1.,80.)}else{y}};
 if !y.iter().all(|v|v.is_finite()){invalid+=1;}for v in y{out.extend_from_slice(&v.to_le_bytes());}
 }
 let latency=if mode=="old"{0}else{soft_clipper::SoftClipper::LATENCY+if mode=="limited"{limiter.latency()}else{0}};
 fs::write(&a[4],out).unwrap();println!("{{\"latency\":{latency},\"invalid\":{invalid},\"elapsed_s\":{}}}",start.elapsed().as_secs_f64());
}
