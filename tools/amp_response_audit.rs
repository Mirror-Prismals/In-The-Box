#[path="../src/class_d.rs"]mod amp;
fn main(){
 println!("config,level,gain,normalized_difference,rms_change_db");
 for config in 0..2{for level in [0.03_f32,0.25,0.9]{for gain in [12.,30.]{
  let mut captures=Vec::new();
  for loose in [false,true]{let mut s=amp::Settings{gain_db:gain,feedback:if loose{0.}else{1.},stiffness:if loose{0.}else{1.},recovery_ms:if loose{500.}else{20.},..Default::default()};
   if config==0{s.stages=2;s.tone_position=0;s.supply=1;s.feedback_tap=0;}else{s.stages=2;s.parallel=true;s.tone_position=2;s.speaker=1;s.supply=0;s.feedback_tap=1;s.half_bridge=true;}
   let mut e=amp::Engine::new(48000.);e.set_settings(&s);let mut y=Vec::new();for i in 0..96000{let t=i as f64/48000.;let env=if i%24000<12000{1.}else{0.1};let x=level as f64*env*((std::f64::consts::TAU*73.*t).sin()+0.2*(std::f64::consts::TAU*1900.*t).sin());let o=e.process_frame([x as f32;2]);if i>=24000{y.push(o[0]as f64);}}captures.push(y);
  }
  let power=|v:&Vec<f64>|v.iter().map(|x|x*x).sum::<f64>();let p0=power(&captures[0]);let p1=power(&captures[1]);let g=(p0/p1).sqrt();let d=captures[0].iter().zip(&captures[1]).map(|(a,b)|(a-g*b).powi(2)).sum::<f64>();println!("{config},{level},{gain},{},{:.6}",(d/p0).sqrt(),10.*(p1/p0).log10());
 }}}
}
