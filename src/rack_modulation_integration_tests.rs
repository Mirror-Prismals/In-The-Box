//! Exercise the published connection controls through the actual five-module rack.
use crate::{
    rack::{Rack, RackAudio, HYACINTH_SLOT, SUMMER_SLOT},
    rack_modulation::{Connections, ModuleContext},
    real_summer::Saturation,
};
use color_distortion_ultra::EmbeddedMode;
use mirror_rack_modulation::{self as signals, ui::ConnectionRequest};
use nih_plug::{prelude::*, wrapper::state::ParamValue};
use std::sync::Arc;

struct Host {
    rack: Arc<Rack>,
}
impl GuiContext for Host {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Vst3
    }
    fn request_resize(&self) -> bool {
        false
    }
    unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
    unsafe fn raw_set_parameter_normalized(&self, p: ParamPtr, v: f32) {
        unsafe {
            p.set_normalized_value(v);
        }
    }
    unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {}
    fn get_state(&self) -> PluginState {
        PluginState {
            version: "integration".into(),
            params: self
                .rack
                .param_map()
                .into_iter()
                .map(|(id, p, _)| {
                    let value = unsafe {
                        match p {
                            ParamPtr::FloatParam(p) => {
                                ParamValue::F32((*p).unmodulated_plain_value())
                            }
                            ParamPtr::IntParam(p) => {
                                ParamValue::I32((*p).unmodulated_plain_value())
                            }
                            ParamPtr::BoolParam(p) => {
                                ParamValue::Bool((*p).unmodulated_plain_value())
                            }
                            ParamPtr::EnumParam(p) => {
                                ParamValue::I32((*p).unmodulated_plain_value())
                            }
                        }
                    };
                    (id, value)
                })
                .collect(),
            fields: self.rack.serialize_fields(),
        }
    }
    fn set_state(&self, state: PluginState) {
        for (id, p, _) in self.rack.param_map() {
            let Some(v) = state.params.get(&id) else {
                continue;
            };
            unsafe {
                match (p, v) {
                    (ParamPtr::FloatParam(p), ParamValue::F32(v)) => {
                        (*p).as_ptr()
                            .set_normalized_value((*p).preview_normalized(*v));
                    }
                    (ParamPtr::IntParam(p), ParamValue::I32(v)) => {
                        (*p).as_ptr()
                            .set_normalized_value((*p).preview_normalized(*v));
                    }
                    (ParamPtr::BoolParam(p), ParamValue::Bool(v)) => {
                        (*p).as_ptr()
                            .set_normalized_value((*p).preview_normalized(*v));
                    }
                    (ParamPtr::EnumParam(p), ParamValue::I32(v)) => {
                        (*p).as_ptr()
                            .set_normalized_value((*p).preview_normalized(*v));
                    }
                    _ => panic!("wrong test state type for {id}"),
                }
            }
        }
        self.rack.deserialize_fields(&state.fields);
    }
}
fn set<P: Param>(parameter: &P, value: P::Plain) {
    unsafe {
        parameter
            .as_ptr()
            .set_normalized_value(parameter.preview_normalized(value));
    }
}
fn config() -> BufferConfig {
    BufferConfig {
        sample_rate: 48_000.,
        min_buffer_size: None,
        max_buffer_size: 128,
        process_mode: ProcessMode::Offline,
    }
}
fn setup(linked: bool, reversed: bool) -> (Arc<Rack>, Arc<Host>, RackAudio) {
    let rack = Arc::new(Rack::new(EmbeddedMode::Effect));
    let host = Arc::new(Host { rack: rack.clone() });
    rack.set_enabled(0, false, host.as_ref());
    rack.set_enabled(HYACINTH_SLOT, true, host.as_ref());
    rack.set_enabled(SUMMER_SLOT, true, host.as_ref());
    set(&rack.real_summer_controls().mode, Saturation::Clean);
    set(&rack.hyacinth_controls().lfos[0].hz, 2.7);
    if reversed {
        rack.swap_positions(2, 3, host.as_ref());
    }
    if linked {
        let generations = rack.links.generations();
        assert!(rack.links.connect(
            &ConnectionRequest {
                source_slot: HYACINTH_SLOT,
                source: signals::LFO as u32,
                target_slot: SUMMER_SLOT,
                target: 2,
                source_generation: generations[HYACINTH_SLOT],
                target_generation: generations[SUMMER_SLOT],
            },
            host.as_ref()
        ));
        set(&rack.links.routes[0].depth, 0.35);
    }
    let audio = RackAudio::new(&rack, &config()).unwrap();
    (rack, host, audio)
}
fn input(frame: usize) -> [f32; 2] {
    let x = (frame as f32 * 0.051).sin() * 0.18;
    [x, x * 0.8]
}
fn render_pair(
    rack: &Rack,
    audio: &mut RackAudio,
    plain_rack: &Rack,
    plain: &mut RackAudio,
    from: usize,
    count: usize,
) -> (f64, f64) {
    let mut difference = 0.;
    let mut signal = 0.;
    for start in (from..from+count).step_by(127) {
        let n=127.min(from+count-start);
        let mut x:Vec<_>=(start..start+n).map(input).collect();
        let mut y=x.clone();
        audio.begin_block(rack,120.);
        plain.begin_block(plain_rack,120.);
        audio.render(&mut x,false);
        plain.render(&mut y,false);
        for (i,(x,y)) in x.into_iter().zip(y).enumerate(){
            assert!(x.into_iter().all(f32::is_finite));
            if start+i-from>2048 {
                difference+=f64::from((x[0]-y[0]).powi(2));
                signal+=f64::from(y[0].powi(2));
            }
        }
        audio.end_block();
        plain.end_block();
    }
    (difference, signal)
}
#[test]
fn actual_hyacinth_lfo_modulates_summer_and_removing_route_restores_unedited_gain() {
    let (rack, _host, mut audio) = setup(true, false);
    let (plain_rack, _plain_host, mut plain) = setup(false, false);
    let gain = rack
        .real_summer_controls()
        .output_trim
        .unmodulated_plain_value();
    let (difference, signal) = render_pair(&rack, &mut audio, &plain_rack, &mut plain, 0, 32_768);
    assert!(
        difference / signal > 0.01,
        "rack connection has no meaningful audio effect"
    );
    assert_eq!(
        rack.real_summer_controls()
            .output_trim
            .unmodulated_plain_value(),
        gain
    );
    set(&rack.links.routes[0].enabled, false);
    let (difference, signal) =
        render_pair(&rack, &mut audio, &plain_rack, &mut plain, 32_768, 8192);
    assert!(
        difference / signal < 1e-10,
        "removed route left gain in the processor"
    );
}
#[test]
fn module_order_is_not_a_connection_endpoint() {
    for reversed in [false, true] {
        let (rack, _host, mut audio) = setup(true, reversed);
        let (plain_rack, _plain_host, mut plain) = setup(false, reversed);
        let row = &rack.links.routes[0];
        assert_eq!(row.source_module.value(), HYACINTH_SLOT as i32);
        assert_eq!(row.target_module.value(), SUMMER_SLOT as i32);
        if reversed {
            assert_eq!(rack.order()[2], SUMMER_SLOT);
            assert_eq!(rack.order()[3], HYACINTH_SLOT);
        }
        let (difference, signal) =
            render_pair(&rack, &mut audio, &plain_rack, &mut plain, 0, 20_480);
        assert!(
            difference / signal > 0.01,
            "connection lost after reorder={reversed}"
        );
    }
}
#[test]
fn whole_rack_state_keeps_connections_but_module_reload_and_unload_break_them() {
    let (rack, host, _audio) = setup(true, true);
    let snapshot = host.get_state();
    assert!(matches!(
        snapshot.params["link_source_module_1"],
        ParamValue::I32(2)
    ));
    assert!(matches!(
        snapshot.params["link_target_module_1"],
        ParamValue::I32(3)
    ));
    let bytes = serde_json::to_vec(&snapshot).unwrap();
    let restored = Arc::new(Rack::new(EmbeddedMode::Effect));
    let restored_host = Arc::new(Host {
        rack: restored.clone(),
    });
    restored_host.set_state(serde_json::from_slice(&bytes).unwrap());
    assert_eq!(restored.order(), rack.order());
    assert_eq!(restored.links.connected(HYACINTH_SLOT), (1, 0));
    let module = ModuleContext {
        parent: restored_host.clone(),
        slot: HYACINTH_SLOT,
    };
    module.set_state(module.get_state());
    assert_eq!(restored.links.connected(HYACINTH_SLOT), (0, 0));
    assert_eq!(restored.links.generations()[HYACINTH_SLOT], 1);
    // Restore a whole rack snapshot, then unload and re-add one of its modules.
    restored_host.set_state(snapshot);
    restored.set_enabled(HYACINTH_SLOT, false, restored_host.as_ref());
    restored.set_enabled(HYACINTH_SLOT, true, restored_host.as_ref());
    assert_eq!(restored.links.connected(HYACINTH_SLOT), (0, 0));
    assert!(!restored.links.routes[0].enabled.value());
    let mut old = restored_host.get_state();
    old.params.retain(|key, _| !key.starts_with("link_"));
    Connections::clear_legacy_state(&mut old);
    assert!((1..=32).all(|i| matches!(
        old.params[&format!("link_enabled_{i}")],
        ParamValue::Bool(false)
    )));
}

#[test]
fn chorima_recall_ignores_removed_parameters_and_only_disconnects_retired_ports() {
    let mut state = PluginState {
        version: "0.8.0".into(),
        params: Default::default(),
        fields: Default::default(),
    };
    state.params.insert("rack_layout".into(), ParamValue::I32(6));
    for prefix in ["chorima_", "chorima2_", "b_chorima_", "b_chorima2_"] {
        for key in ["dry", "noteTranspose", "noteScaleLock", "microRoute", "adtRoute",
            "motion_macro_1", "filter0Type", "lfo0Hz", "echoCount"] {
            state.params.insert(format!("{prefix}{key}"), ParamValue::F32(1.));
        }
    }
    let routes = [
        (6, signals::OUTPUT_AUDIO, 3, 1, false),
        (2, signals::MACRO, 3, 1, true),
        (12, signals::MACRO, 3, 4, false),
        (13, signals::SEQ, 2, 2, false),
        (32, signals::ENV, 3, 1, false),
        (33, signals::LFO, 12, 1, false),
        (2, signals::LFO, 12, 14, false),
        (2, signals::LFO, 33, 15, false),
        (32, signals::INPUT_AMPLITUDE, 13, 34, false),
        (12, signals::OUTPUT_AUDIO, 33, 42, false),
        (2, signals::MACRO, 32, 13, false),
    ];
    for (i, (from, source, to, target, _)) in routes.iter().copied().enumerate() {
        let n = i + 1;
        state.params.insert(format!("link_enabled_{n}"), ParamValue::Bool(true));
        for (field, value) in [("source_module", from), ("source", source), ("target_module", to), ("target", target)] {
            state.params.insert(format!("link_{field}_{n}"), ParamValue::I32(value as i32));
        }
    }
    crate::restore_rack_layout(&mut state);
    for (i, (_, _, _, _, expected)) in routes.into_iter().enumerate() {
        assert!(matches!(state.params[&format!("link_enabled_{}",i+1)], ParamValue::Bool(v) if v == expected));
    }
    assert!(!state.params.keys().any(|k| crate::removed_module_key(k)));
}

#[test]
#[ignore = "Loads an installed effect. Set ITB_TEST_VST3 and ITB_TEST_TARGET for other plug-ins."]
fn vst3_color_envelope_round_trip() {
    use crate::vst3_host::{self as vst, FIRST};
    let name=std::env::var("ITB_TEST_VST3").unwrap_or("Class D".into());
    let target=std::env::var("ITB_TEST_TARGET").unwrap_or("Gain".into());
    let (path,_)=vst::installed().into_iter().find(|(_,stem)|stem==&name).expect("Install test VST3");
    let (uid,label)=vst::classes(&path).remove(0);
    let init=||{
        let rack=Arc::new(Rack::new(EmbeddedMode::Effect));
        let host=Arc::new(Host{rack:rack.clone()});
        let audio=RackAudio::new(&rack,&config()).unwrap();
        (rack,host,audio)
    };
    let (rack,host,mut audio)=init();
    rack.vst3.load(0,vst::Patch::new(&path,uid,label),&path).unwrap();
    rack.swap_positions(FIRST,1,host.as_ref());
    let slot=&rack.vst3.slots[0];
    let param=slot.targets().into_iter().find(|(_,label)|label==&target).unwrap().0;
    let params=slot.view().0;
    let knob=params[param as usize-1].as_ref().unwrap();
    knob.set(0.4);
    let (other,other_host,mut plain)=init();
    other_host.set_state(host.get_state());
    assert!(other.enabled(FIRST));
    let g=rack.links.generations();
    assert!(rack.links.connect(&ConnectionRequest{
        source_slot:0,source:signals::ENV as u32,target_slot:FIRST,target:param,
        source_generation:g[0],target_generation:g[FIRST],
    },host.as_ref()));
    let note=NoteEvent::NoteOn{timing:0,voice_id:None,channel:0,note:64,velocity:1.};
    for (engine,params) in [(&mut audio,&rack),(&mut plain,&other)] {
        engine.begin_block(params,120.);
        engine.event(note);
    }
    if name=="Brusfri" {
        // This denoiser passes audio through until it has learned a noise profile.
        let learn=slot.targets().into_iter().find(|(_,label)|label=="Learn").unwrap().0 as usize - 1;
        let reference=other.vst3.slots[0].view().0;
        for v in [1.,0.] {
            for list in [&params,&reference]{list[learn].as_ref().unwrap().set(v);}
            if v==0.{break;}
            for frame in 0..65536 {
                if frame%128==0{audio.begin_block(&rack,120.);plain.begin_block(&other,120.);}
                let noise=[0.005*(frame as f32*1.21).sin();2];
                audio.frame(noise,false);
                plain.frame(noise,false);
                if frame%128==127{audio.end_block();plain.end_block();}
            }
        }
    }
    match name.as_str(){
        "Class D"=>assert_eq!(audio.block_latency(),240),
        "SyndtSphere"=>assert_eq!(audio.block_latency(),0),
        "Brusfri"=>assert_eq!(audio.block_latency(),960),
        _=>{}
    }
    let (change,energy)=render_pair(&rack,&mut audio,&other,&mut plain,0,16384);
    eprintln!("{name} {target}: difference={change} energy={energy} latency={} route={:?}",audio.block_latency(),rack.links.display_routes());
    assert!(energy>0.01 && change>energy*0.00001);
    assert!(slot.view().1.is_empty());
    assert_eq!(knob.value(),0.4);
    let state=host.get_state();
    assert!(state.fields.contains_key("vst3_bank"));
    assert!(state.fields.contains_key("b_vst3_bank"));
    other_host.set_state(state);
    let restored=&other.vst3.slots[0];
    assert_eq!(restored.targets(),slot.targets());
    assert_eq!(restored.view().0[param as usize-1].as_ref().unwrap().value(),0.4);
    assert!(other.links.routes[0].enabled.value());
    assert_eq!(other.links.routes[0].target.value(),param as i32);
    other.move_position(1,2,other_host.as_ref());
    assert_eq!(other.order()[2],FIRST);
    other.set_enabled(FIRST,false,other_host.as_ref());
    assert!(!other.links.routes[0].enabled.value() && !restored.occupied());
}

#[test]
fn vst3_missing_plugin_keeps_slot_and_routes_without_loading_preset_paths() {
    use crate::vst3_host::FIRST;
    let rack=Arc::new(Rack::new(EmbeddedMode::Effect));
    let host=Host{rack:rack.clone()};
    let mut audio=RackAudio::new(&rack,&config()).unwrap();
    rack.set_enabled(0,false,&host);
    rack.b.swap_positions(FIRST,0,&host);
    let mut state=host.get_state();
    let raw=r#"[{"uid":"00","file":"../../missing.vst3","name":"Missing","state":"","params":[[4294967294,0.3]]},null,null,null,null]"#;
    state.fields.insert("b_vst3_bank".into(),raw.into());
    host.set_state(state);
    audio.begin_block(&rack,120.);
    assert_eq!(audio.block_latency(),0);
    assert!(audio.frame([0.1,0.2],false)[0].is_finite());
    let slot=&rack.b.vst3.slots[0];
    assert!(rack.b.enabled(FIRST) && !slot.view().1.is_empty());
    assert_eq!(slot.name(),"Missing");
    assert!(host.get_state().fields["b_vst3_bank"].contains("4294967294"));
}

#[test]
#[ignore = "Requires Class D.vst3"]
fn guest_batch_and_sample_reference_match_with_irregular_buffers() {
    use crate::vst3_host::{self as vst,FIRST};
    let rack=Arc::new(Rack::new(EmbeddedMode::Effect));
    let host=Host{rack:rack.clone()};
    rack.set_enabled(0,false,&host);
    let mut audio=RackAudio::new(&rack,&config()).unwrap();
    let (path,_)=vst::installed().into_iter().find(|(_,name)|name=="Class D").unwrap();
    let (uid,label)=vst::classes(&path).remove(0);
    for i in 0..2 {
        rack.vst3.load(i,vst::Patch::new(&path,uid.clone(),label.clone()),&path).unwrap();
        let pos=rack.order().iter().position(|&x|x==FIRST+i).unwrap();
        rack.swap_positions(pos,i,&host);
    }
    let reference=Arc::new(Rack::new(EmbeddedMode::Effect));
    let other=Host{rack:reference.clone()};
    let mut plain=RackAudio::new(&reference,&config()).unwrap();
    other.set_state(host.get_state());
    let mut at=0;
    for feedback in [false,true] {
        if feedback {
            for (r,h) in [(&rack,&host),(&reference,&other)] {
                let g=r.links.generations();
                assert!(r.links.connect(&ConnectionRequest{
                    source_slot:FIRST+1,source:signals::OUTPUT_AUDIO as u32,
                    target_slot:FIRST,target:1,source_generation:g[FIRST+1],target_generation:g[FIRST],
                },h));
            }
        }
        for n in [1,7,31,32,33,65,127,101,99,111,64,95,112,82,59,112] {
            audio.begin_block(&rack,120.);
            plain.begin_block(&reference,120.);
            assert_eq!(audio.block_latency(),480);
            let mut buf:Vec<_>=(at..at+n).map(input).collect();
            audio.render(&mut buf,false);
            for y in buf {
                let expected=plain.frame(input(at),false);
                assert!((expected[0]-y[0]).abs()<1e-6,"sample {at}, {expected:?} vs {y:?}");
                at+=1;
            }
            audio.end_block();
            plain.end_block();
        }
    }
}
