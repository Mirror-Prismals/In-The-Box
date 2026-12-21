//! Native host-entry tests: real Plugin::process calls with timestamped events,
//! transport information, and main/auxiliary audio buffers.
use super::*;
use std::collections::{BTreeMap, VecDeque};

struct Host {
    events: VecDeque<NoteEvent<()>>,
    transport: Transport,
}
impl Host {
    fn new(sample_rate: f32, tempo: f64, events: impl IntoIterator<Item = NoteEvent<()>>) -> Self {
        // This pinned NIH version exposes Transport's numeric/Option fields but
        // keeps its constructor and position fields private. Every field in this
        // specific type accepts an all-zero representation; no references,
        // pointers, or collection invariants are involved. Set the public timing
        // fields explicitly before handing it to Plugin::process.
        let mut transport: Transport = unsafe { std::mem::zeroed() };
        transport.sample_rate = sample_rate;
        transport.tempo = Some(tempo);
        Self {
            events: events.into_iter().collect(),
            transport,
        }
    }
}
impl ProcessContext<ColorDistortionUltra> for Host {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Vst3
    }
    fn execute_background(&self, _: ()) {}
    fn execute_gui(&self, _: ()) {}
    fn transport(&self) -> &Transport {
        &self.transport
    }
    fn next_event(&mut self) -> Option<NoteEvent<()>> {
        self.events.pop_front()
    }
    fn send_event(&mut self, _: NoteEvent<()>) {}
    fn set_latency_samples(&self, _: u32) {}
    fn set_current_voice_capacity(&self, _: u32) {}
}
struct InitHost;
impl InitContext<ColorDistortionUltra> for InitHost {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Vst3
    }
    fn execute(&self, _: ()) {}
    fn set_latency_samples(&self, _: u32) {}
    fn set_current_voice_capacity(&self, _: u32) {}
}
fn on(timing: u32, channel: u8, note: u8) -> NoteEvent<()> {
    NoteEvent::NoteOn {
        timing,
        voice_id: None,
        channel,
        note,
        velocity: 0.8,
    }
}
fn off(timing: u32, channel: u8, note: u8) -> NoteEvent<()> {
    NoteEvent::NoteOff {
        timing,
        voice_id: None,
        channel,
        note,
        velocity: 0.0,
    }
}
fn make_plugin(mode: SynthesisMode, trigger: i32, wet: f32) -> ColorDistortionUltra {
    let mut controls = UltraControls::default();
    let oscillator = &mut controls.oscillators[0];
    oscillator.trigger = IntParam::new("Trigger", trigger, IntRange::Linear { min: 0, max: 2 });
    oscillator.engine = Arc::new(Controls {
        mode: EnumParam::new("Engine", mode),
        wet: FloatParam::new("Wet", wet, FloatRange::Linear { min: 0.0, max: 1.0 }),
        gain: FloatParam::new(
            "Gain",
            0.2,
            FloatRange::Linear {
                min: 0.0,
                max: 0.35,
            },
        ),
        su3_wet: FloatParam::new("SU3 Wet", wet, FloatRange::Linear { min: 0.0, max: 1.0 }),
        su3_level: FloatParam::new("SU3 Gain", 0.2, FloatRange::Linear { min: 0.0, max: 0.3 }),
        ..Controls::default()
    });
    let controls = Arc::new(controls);
    ColorDistortionUltra {
        prediction_clock: Default::default(),
        runtime: Box::new(Runtime::new(48000.0, &controls)),
        controls,
        display: Arc::new(UltraDisplay::default()),
    }
}
fn process(
    plugin: &mut ColorDistortionUltra,
    main: &mut [Vec<f32>],
    external: Option<&mut [Vec<f32>]>,
    tempo: f64,
    events: impl IntoIterator<Item = NoteEvent<()>>,
) {
    let frames = main.first().map_or(0, Vec::len);
    assert!(main.iter().all(|channel| channel.len() == frames));
    let mut buffer = Buffer::default();
    // The backing vectors remain alive and unresized through the process call.
    unsafe {
        buffer.set_slices(frames, |slices| {
            *slices = main.iter_mut().map(Vec::as_mut_slice).collect()
        });
    }
    let mut inputs = Vec::new();
    if let Some(channels) = external {
        assert!(channels.iter().all(|channel| channel.len() == frames));
        let mut auxiliary = Buffer::default();
        unsafe {
            auxiliary.set_slices(frames, |slices| {
                *slices = channels.iter_mut().map(Vec::as_mut_slice).collect()
            });
        }
        inputs.push(auxiliary);
    }
    let mut auxiliary = AuxiliaryBuffers {
        inputs: &mut inputs,
        outputs: &mut [],
    };
    let mut host = Host::new(48000.0, tempo, events);
    assert_eq!(
        plugin.process(&mut buffer, &mut auxiliary, &mut host),
        ProcessStatus::KeepAlive
    );
    assert!(
        host.events.is_empty(),
        "timestamped host events were not consumed"
    );
}

#[test]
fn host_note_offsets_and_release_are_sample_accurate_in_midi_and_lock() {
    const N: usize = 4096;
    const DELAY: usize = 137;
    const OFF: usize = 1901;
    for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
        for trigger in [1, 2] {
            let mut delayed = make_plugin(mode, trigger, 1.0);
            let mut reference = make_plugin(mode, trigger, 1.0);
            let mut delayed_audio = vec![vec![0.0; N]; 2];
            let mut reference_audio = vec![vec![0.0; N - DELAY]; 2];
            process(
                &mut delayed,
                &mut delayed_audio,
                None,
                120.0,
                [on(DELAY as u32, 1, 69), off(OFF as u32, 1, 69)],
            );
            process(
                &mut reference,
                &mut reference_audio,
                None,
                120.0,
                [on(0, 1, 69), off((OFF - DELAY) as u32, 1, 69)],
            );
            for channel in 0..2 {
                assert!(delayed_audio[channel][..DELAY].iter().all(|&x| x == 0.0));
                assert_eq!(
                    &delayed_audio[channel][DELAY..],
                    reference_audio[channel].as_slice(),
                    "mode {mode:?}, trigger {trigger}"
                );
                assert!(delayed_audio[channel][DELAY..OFF]
                    .iter()
                    .any(|x| x.abs() > 1e-6));
                assert!(delayed_audio[channel][3600..].iter().all(|&x| x == 0.0));
            }
        }
    }
}

#[test]
fn host_external_audio_takes_precedence_and_dry_is_mixed_once() {
    for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
        for trigger in [0, 1, 2] {
            let mut plugin = make_plugin(mode, trigger, 0.0);
            let mut main = vec![vec![0.8; 2048], vec![0.7; 2048]];
            let mut aux = vec![vec![0.3; 2048], vec![-0.15; 2048]];
            // Free mode keeps the source engines' 20 ms startup fade even
            // on their dry path. The MIDI dry path is mixed once outside voices.
            let expected_free = if trigger == 0 {
                let mut reference =
                    ColorEngine::new(48000.0, &plugin.controls.oscillators[0].engine);
                Some(
                    (0..2048)
                        .map(|_| {
                            reference.frame(0.3, -0.15, &plugin.controls.oscillators[0].engine)
                        })
                        .collect::<Vec<_>>(),
                )
            } else {
                None
            };
            process(
                &mut plugin,
                &mut main,
                Some(&mut aux),
                120.0,
                [on(0, 1, 60), on(0, 2, 64), on(0, 3, 67)],
            );
            if let Some(expected) = expected_free {
                for (i, expected) in expected.into_iter().enumerate() {
                    assert_eq!([main[0][i], main[1][i]], expected);
                }
            } else {
                assert!(main[0].iter().all(|x| (*x - 0.06).abs() < 1e-6));
                assert!(main[1].iter().all(|x| (*x + 0.03).abs() < 1e-6));
            }
        }
    }
}

#[test]
fn host_mono_aux_duplicates_aux_left_instead_of_main_right() {
    for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
        let mut plugin = make_plugin(mode, 1, 0.0);
        let mut main = vec![vec![0.8; 512], vec![-0.9; 512]];
        let mut aux = vec![vec![0.25; 512]];
        process(
            &mut plugin,
            &mut main,
            Some(&mut aux),
            120.0,
            [on(0, 0, 60)],
        );
        for channel in main {
            assert!(channel.iter().all(|x| (*x - 0.05).abs() < 1e-6));
        }
    }
}

#[test]
fn host_empty_aux_falls_back_to_main_and_mono_main_is_supported() {
    for channels in [1, 2] {
        let mut plugin = make_plugin(SynthesisMode::Original, 0, 0.0);
        let mut main = vec![vec![0.35; 512]; channels];
        let mut empty_aux = vec![];
        let mut reference = ColorEngine::new(48000.0, &plugin.controls.oscillators[0].engine);
        let expected = (0..512)
            .map(|_| reference.frame(0.35, 0.35, &plugin.controls.oscillators[0].engine))
            .collect::<Vec<_>>();
        process(&mut plugin, &mut main, Some(&mut empty_aux), 120.0, []);
        for (i, expected) in expected.into_iter().enumerate() {
            if channels == 1 {
                assert_eq!(main[0][i], (expected[0] + expected[1]) * 0.5);
            } else {
                assert_eq!([main[0][i], main[1][i]], expected);
            }
        }
    }
}

#[test]
fn host_transport_tempo_reaches_the_modulation_sources() {
    for tempo in [60.0, 120.0, 187.0] {
        let mut plugin = make_plugin(SynthesisMode::Original, 1, 1.0);
        let mut controls = UltraControls::default();
        controls.lfos[0].sync = BoolParam::new("Sync", true);
        controls.lfos[0].beats = FloatParam::new(
            "Beats",
            2.0,
            FloatRange::Linear {
                min: 0.0625,
                max: 32.0,
            },
        );
        plugin.controls = Arc::new(controls);
        plugin.runtime = Box::new(Runtime::new(48000.0, &plugin.controls));
        let mut main = vec![vec![0.0; 4800]; 2];
        process(&mut plugin, &mut main, None, tempo, []);
        let actual = f32::from_bits(plugin.display.sources[4].load(Ordering::Relaxed));
        let expected =
            (std::f64::consts::TAU * (tempo / 60.0 / 2.0) * 4799.0 / 48000.0).sin() as f32;
        assert!(
            (actual - expected).abs() < 0.0001,
            "tempo {tempo}: actual {actual}, expected {expected}"
        );
    }
}

#[test]
fn host_initialize_accepts_advertised_mono_and_stereo_layouts() {
    for layout in ColorDistortionUltra::AUDIO_IO_LAYOUTS {
        let channels = layout.main_output_channels.unwrap().get();
        assert!([1, 2].contains(&channels));
        for rate in [8000.0, 44100.0, 48000.0, 96000.0] {
            let mut plugin = make_plugin(SynthesisMode::Original, 1, 1.0);
            let config = BufferConfig {
                sample_rate: rate,
                min_buffer_size: None,
                max_buffer_size: 512,
                process_mode: ProcessMode::Realtime,
            };
            assert!(plugin.initialize(layout, &config, &mut InitHost));
        }
    }
    assert_eq!(ColorDistortionUltra::MIDI_INPUT, MidiConfig::MidiCCs);
    assert!(ColorDistortionUltra::SAMPLE_ACCURATE_AUTOMATION);
}

#[test]
fn every_ultra_parameter_survives_plain_host_state_serialization() {
    use nih_plug::wrapper::state::{ParamValue, PluginState};
    let controls = UltraControls::default();
    let map = controls.param_map();
    // Mirror the pinned wrapper's public state representation. Its state
    // apply/serialize helper functions are crate-private, so actual processor
    // save/reload belongs in the VST3 wrapper validation, not this unit test.
    let values: BTreeMap<String, ParamValue> = map
        .iter()
        .map(|(id, parameter, _)| {
            // `controls` stays alive and immutable while these typed pointers are read.
            let value = unsafe {
                match *parameter {
                    ParamPtr::FloatParam(p) => ParamValue::F32((*p).unmodulated_plain_value()),
                    ParamPtr::IntParam(p) => ParamValue::I32((*p).unmodulated_plain_value()),
                    ParamPtr::BoolParam(p) => ParamValue::Bool((*p).unmodulated_plain_value()),
                    ParamPtr::EnumParam(p) => match (*p).unmodulated_plain_id() {
                        Some(id) => ParamValue::String(id.to_owned()),
                        None => ParamValue::I32((*p).unmodulated_plain_value()),
                    },
                }
            };
            (id.clone(), value)
        })
        .collect();
    assert_eq!(
        values.len(),
        map.len(),
        "a nested parameter was overwritten by a duplicate ID"
    );
    assert!(
        values.len() > 250,
        "the complete Ultra controls must be exposed to host state"
    );
    let state = PluginState {
        version: ColorDistortionUltra::VERSION.into(),
        params: values,
        fields: controls.serialize_fields(),
    };
    let encoded = serde_json::to_vec(&state).unwrap();
    let decoded: PluginState = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(
        serde_json::to_value(state).unwrap(),
        serde_json::to_value(decoded).unwrap()
    );
}

#[cfg(feature = "vst3")]
#[test]
fn ultra_sample_rate_negotiation_matches_initialization_bounds() {
    for rate in [8000.0, 44100.0, 48000.0, 192000.0, 768000.0] {
        assert!(ColorDistortionUltra::supports_sample_rate(rate));
    }
    for rate in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        -1.0,
        0.0,
        7999.999,
        768000.001,
        1e20,
    ] {
        assert!(
            !ColorDistortionUltra::supports_sample_rate(rate),
            "accepted {rate}"
        );
    }
    let layout = &ColorDistortionUltra::AUDIO_IO_LAYOUTS[0];
    let mut plugin = make_plugin(SynthesisMode::Original, 1, 1.0);
    for rate in [f32::NAN, f32::INFINITY, 0.0, 7999.0, 768001.0] {
        let config = BufferConfig {
            sample_rate: rate,
            min_buffer_size: None,
            max_buffer_size: 512,
            process_mode: ProcessMode::Realtime,
        };
        assert!(!plugin.initialize(layout, &config, &mut InitHost));
    }
}

#[test]
fn midi_rate_follows_keys_while_lock_ignores_keys() {
    for mode in [SynthesisMode::Original,SynthesisMode::Su3] {
        let render=|trigger,note| {
            let mut plugin=make_plugin(mode,trigger,1.);
            let mut audio=vec![vec![0.;8192];2];
            process(&mut plugin,&mut audio,None,120.,[on(0,0,note)]);
            audio
        };
        let low=render(1,48);let high=render(1,72);
        assert_ne!(low,high,"MIDI must change circuit clock: {mode:?}");
        assert_eq!(render(2,48),render(2,72),"Lock must keep manual circuit clock: {mode:?}");
    }
}
