// Render parity fixtures using the original EffectsLab source.
#[path="../../../../EffectsLab/src/delay.rs"]mod delay;
#[path="../../../../EffectsLab/src/resonator.rs"]mod resonator;
use std::io::Write;
fn main(){let mut out=std::fs::File::create(std::env::args().nth(1).unwrap()).unwrap();
for mode in 0..3{let mut r=resonator::ResonatorModes::new(48000.);let mut p=[0.;32];
let values:[f32;21]=[25.,1.8,75.,50.,8000.,80.,19.,31.,47.,67.,30.,70.,0.,0.,mode as f32,0.,0.,23.,37.,53.,73.];
for i in 0..21{p[i]=values[i] as f64;}
for i in 0..8192{let x=if i==0{[0.25_f32,-0.1]}else if i==17{[-0.05,0.15]}else{[0.;2]};let input=x.map(f64::from);let wet=r.tick(input,&p,48000.,i==0);for c in 0..2{out.write_all(&((input[c]*0.75+wet[c]*0.25)as f32).to_le_bytes()).unwrap();}}
}}
