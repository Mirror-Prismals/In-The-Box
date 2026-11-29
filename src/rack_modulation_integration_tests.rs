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
    for frame in from..from + count {
        if frame == from || frame % 128 == 0 {
            audio.begin_block(rack, 120.);
            plain.begin_block(plain_rack, 120.);
        }
        let x = audio.frame(input(frame), false);
        let y = plain.frame(input(frame), false);
        assert!(x.into_iter().all(f32::is_finite));
        if frame - from > 2048 {
            difference += f64::from((x[0] - y[0]).powi(2));
            signal += f64::from(y[0].powi(2));
        }
        if frame % 128 == 127 {
            audio.end_block();
            plain.end_block();
        }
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
