#[path="../src/class_d.rs"]mod amp;
use std::{env,fs};
fn main(){let a:Vec<_>=env::args().collect();let config:usize=a[1].parse().unwrap();let loose=a[2]=="loose";let gain:f32=a[3].parse().unwrap();let fs_hz:f32=a[4].parse().unwrap();let mut s=amp::Settings{gain_db:gain,feedback:if loose{0.}else{1.},stiffness:if loose{0.}else{1.},recovery_ms:if loose{500.}else{20.},..Default::default()};
if config==0{s.stages=2;s.tone_position=0;s.supply=1;s.feedback_tap=0;}else{s.stages=2;s.parallel=true;s.tone_position=2;s.speaker=1;s.supply=0;s.feedback_tap=1;s.half_bridge=true;}
let mut e=amp::Engine::new(fs_hz);e.set_settings(&s);let input=fs::read(&a[5]).unwrap();let mut out=Vec::with_capacity(input.len());for b in input.chunks_exact(4){let x=f32::from_le_bytes(b.try_into().unwrap());let y=e.process_frame([x;2]);out.extend_from_slice(&y[0].to_le_bytes());}fs::write(&a[6],out).unwrap();}
