//! S / Resonator: EffectsLab's four-resonator network, unchanged signal equations.
use crate::{params::*,s_resonator::ResonatorModes,Stereo,Telemetry};
pub struct SEngine{network:ResonatorModes,sr:f64,current:[f64;32],target:[f64;32],smooth:f64,first:bool,telemetry:Telemetry}
impl SEngine{
 pub fn new(sr:f64)->Self{let mut out=Self{network:ResonatorModes::new(sr),sr,current:[0.;32],target:[0.;32],smooth:1.-(-1./(sr*0.01)).exp(),first:true,telemetry:Telemetry::default()};out.configure(&original_values());out.current=out.target;out}
 pub fn configure(&mut self,v:&Values){
  for i in 0..21{let mut value=plain(v,SFirst+i);if [0,2,3,5,10,11,12].contains(&i){value*=100.;}self.target[i]=value as f32 as f64;}
 }
 pub fn clear(&mut self){self.network.reset();self.current=self.target;self.first=true;self.telemetry=Telemetry::default();}
 pub fn hard_reset(&mut self){self.clear();}
 pub fn telemetry(&self)->Telemetry{self.telemetry}
 pub fn tick(&mut self,l:f64,r:f64)->Stereo{
  if self.first{self.current=self.target;}
  for i in 0..21{if i==14{self.current[i]=self.target[i];}else{self.current[i]+=self.smooth*(self.target[i]-self.current[i]);}}
  let x=[l,r].map(|v|if v.is_finite(){v as f32 as f64}else{0.});
  let wet=self.network.tick(x,&self.current,self.sr,self.first);self.first=false;
  let mix=self.current[0]*0.01;let gain=10_f64.powf(self.current[13]/20.);
  let y=std::array::from_fn::<_,2,_>(|i|((x[i]*(1.-mix)+wet[i]*mix)*gain) as f32 as f64);
  let levels=self.network.levels();
  for i in 0..4{let value=if self.current[14]<0.5{levels[0][i].abs()}else{(levels[1][i].abs()+levels[2][i].abs())*0.5};self.telemetry.activity[i]=value as f32;self.telemetry.energy[i]=(value*value) as f32;self.telemetry.position[i]=(self.current[6+i]/150.) as f32;}
  Stereo{l:y[0],r:y[1]}
 }
}
