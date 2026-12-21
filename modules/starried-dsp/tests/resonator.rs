#![allow(non_upper_case_globals)]
use starried_dsp::{params::*,Processor,SEngine};
fn input(i:usize)->[f64;2]{if i==0{[0.25_f32,-0.1].map(f64::from)}else if i==17{[-0.05_f32,0.15].map(f64::from)}else{[0.;2]}}
#[test]fn all_three_routings_match_original_effectslab_samples(){
 let bytes=include_bytes!("../reference/resonator.f32le");
 for mode in 0..3{let mut engine=SEngine::new(48000.);let mut values=original_values();values[SMode]=mode as f64/2.;engine.configure(&values);engine.hard_reset();
 for i in 0..8192{let x=input(i);let y=engine.tick(x[0],x[1]);for(c,v)in [y.l,y.r].into_iter().enumerate(){let at=((mode*8192+i)*2+c)*4;let expected=f32::from_le_bytes(bytes[at..at+4].try_into().unwrap());assert_eq!((v as f32).to_bits(),expected.to_bits(),"mode={mode} frame={i} ch={c}");}}
 }
}
#[test]fn resonator_participates_in_chain_bypass_reordering_and_state(){
 let mut v=default_values();v[SSelected]=1.;v[SEnabled]=1.;for e in 0..3{v[BranchEnabled0+e]=0.;}
 assert_eq!(engine_order(&v),[0,1,3,2]);
 let mut p=Processor::new(48000.).unwrap();p.set_values(v).unwrap();p.hard_reset();assert_eq!(p.selected_engine(),3);
 let mut direct=SEngine::new(48000.);let n=p.latency_samples();let mut expected=vec![[0.;2];8192+n];
 for i in 0..8192{let x=input(i);let y=direct.tick(x[0],x[1]);expected[i+n]=[y.l,y.r];let actual=p.tick(x[0],x[1]);assert_eq!([actual.l,actual.r],expected[i]);}
 assert!(p.telemetry(3).is_some());
 v[SPosition]=0.;v[SMode]=1.;v[SRightDelay]=0.3;v[SCoupling]=0.2;
 let restored=decode_state(&encode_state(&v)).unwrap();assert_eq!(restored,v);assert_eq!(engine_order(&restored)[0],3);
 p.set_values(restored).unwrap();p.set_parameter(SEnabled,0.);p.hard_reset();for i in 0..n+100{let y=p.tick(0.1,-0.1);assert_eq!([y.l,y.r],if i<n{[0.;2]}else{[0.1,-0.1]});}
}
#[test]fn version_four_keeps_q_r_t_selection_and_order_with_s_off(){
 let mut v=default_values();v[Engine]=0.5;v[OrderSlot0]=1.;v[OrderSlot1]=0.;v[OrderSlot2]=0.5;
 let defs=DEFINITIONS.iter().filter(|d|!matches!(d.id,SSelected|SPosition|SEnabled)&&!(SFirst..=SLast).contains(&d.id)).collect::<Vec<_>>();
 let mut b=Vec::new();for n in [0x53545244_u32,4,defs.len()as u32]{b.extend(n.to_le_bytes());}for d in defs{b.extend((d.id as u32).to_le_bytes());b.extend(v[d.id].to_le_bytes());}
 let restored=decode_state(&b).unwrap();assert_eq!(restored[SEnabled],0.);assert_eq!(selected_engine(&restored),1);assert_eq!(engine_order(&restored).into_iter().filter(|e|*e!=3).collect::<Vec<_>>(),[2,0,1]);
}
