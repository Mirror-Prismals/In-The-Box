//! Exercise the actual host entry point, including event offsets and sidechain routing.
use super::*;
use std::collections::VecDeque;

#[derive(Default)]
struct Host {
    events: VecDeque<NoteEvent<()>>,
}
impl Host {
    fn new(events: impl IntoIterator<Item = NoteEvent<()>>) -> Self {
        Self {
            events: events.into_iter().collect(),
        }
    }
}
impl ProcessContext<InterferenceFeedback> for Host {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Vst3
    }
    fn execute_background(&self, _: ()) {}
    fn execute_gui(&self, _: ()) {}
    fn transport(&self) -> &Transport {
        panic!("This plugin stores its initialized sample rate")
    }
    fn next_event(&mut self) -> Option<NoteEvent<()>> {
        self.events.pop_front()
    }
    fn send_event(&mut self, _: NoteEvent<()>) {}
    fn set_latency_samples(&self, _: u32) {}
    fn set_current_voice_capacity(&self, _: u32) {}
}

fn plugin(mode: SynthesisMode, triggered: bool, wet: f32) -> InterferenceFeedback {
    let controls = Arc::new(Controls {
        mode: EnumParam::new("Engine", mode),
        midi_trigger: BoolParam::new("MIDI triggered circuit", triggered),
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
        su3_level: FloatParam::new(
            "SU3 Gain",
            0.2,
            FloatRange::Linear {
                min: 0.0,
                max: 0.30,
            },
        ),
        ..Controls::default()
    });
    let mut plugin = InterferenceFeedback::default();
    plugin.engine = ColorEngine::new(48000.0, &controls);
    plugin.midi = midi::MidiEngine::new(48000.0, &controls);
    plugin.midi_mix = if triggered { 1.0 } else { 0.0 };
    plugin.sample_rate = 48000.0;
    plugin.controls = controls;
    plugin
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

fn process(
    plugin: &mut InterferenceFeedback,
    main: &mut [Vec<f32>; 2],
    external: Option<&mut [Vec<f32>; 2]>,
    events: impl IntoIterator<Item = NoteEvent<()>>,
) {
    let frames = main[0].len();
    assert_eq!(main[1].len(), frames);
    let mut buffer = Buffer::default();
    let [left, right] = main;
    // Both backing vectors stay alive until process() returns, and their
    // lengths match. None of the vectors are resized while the slices exist.
    unsafe {
        buffer.set_slices(frames, |slices| *slices = vec![left, right]);
    }
    let mut inputs = Vec::new();
    if let Some([left, right]) = external {
        assert_eq!(left.len(), frames);
        assert_eq!(right.len(), frames);
        let mut sidechain = Buffer::default();
        unsafe {
            sidechain.set_slices(frames, |slices| *slices = vec![left, right]);
        }
        inputs.push(sidechain);
    }
    let mut aux = AuxiliaryBuffers {
        inputs: &mut inputs,
        outputs: &mut [],
    };
    let mut host = Host::new(events);
    assert_eq!(
        plugin.process(&mut buffer, &mut aux, &mut host),
        ProcessStatus::KeepAlive
    );
    assert!(host.events.is_empty(), "host MIDI queue was not consumed");
}

#[test]
fn process_respects_note_on_and_note_off_sample_offsets() {
    const FRAMES: usize = 4096;
    const DELAY: usize = 137;
    const OFF: usize = 1901;
    for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
        let mut delayed = plugin(mode, true, 1.0);
        let mut reference = plugin(mode, true, 1.0);
        let mut delayed_output = [vec![0.0; FRAMES], vec![0.0; FRAMES]];
        let mut reference_output = [vec![0.0; FRAMES - DELAY], vec![0.0; FRAMES - DELAY]];
        process(
            &mut delayed,
            &mut delayed_output,
            None,
            [on(DELAY as u32, 1, 69), off(OFF as u32, 1, 69)],
        );
        process(
            &mut reference,
            &mut reference_output,
            None,
            [on(0, 1, 69), off((OFF - DELAY) as u32, 1, 69)],
        );
        for channel in 0..2 {
            assert!(delayed_output[channel][..DELAY].iter().all(|&x| x == 0.0));
            assert_eq!(
                &delayed_output[channel][DELAY..],
                reference_output[channel].as_slice()
            );
            assert!(delayed_output[channel][DELAY..OFF]
                .iter()
                .any(|x| x.abs() > 1e-6));
            assert!(delayed_output[channel][3600..].iter().all(|&x| x == 0.0));
        }
    }
}

#[test]
fn process_prefers_external_audio_and_mixes_dry_once_with_many_notes() {
    for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
        let mut instrument = plugin(mode, true, 0.0);
        let mut output = [vec![0.8; 2048], vec![0.7; 2048]];
        let mut external = [vec![0.3; 2048], vec![-0.15; 2048]];
        process(
            &mut instrument,
            &mut output,
            Some(&mut external),
            [on(0, 1, 60), on(0, 2, 64), on(0, 3, 67)],
        );
        assert!(output[0].iter().all(|x| (*x - 0.06).abs() < 1e-6));
        assert!(output[1].iter().all(|x| (*x + 0.03).abs() < 1e-6));
    }
}

#[test]
fn free_process_remains_exact_with_midi_events_present() {
    for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
        let mut effect = plugin(mode, false, 0.7);
        let mut reference = ColorEngine::new(48000.0, &effect.controls);
        let mut output = [
            (0..512)
                .map(|i| (i as f32 * 0.013).sin() * 0.2)
                .collect::<Vec<_>>(),
            (0..512)
                .map(|i| (i as f32 * 0.021).cos() * 0.2)
                .collect::<Vec<_>>(),
        ];
        let expected: Vec<[f32; 2]> = output[0]
            .iter()
            .zip(&output[1])
            .map(|(&left, &right)| reference.frame(left, right, &effect.controls))
            .collect();
        process(
            &mut effect,
            &mut output,
            None,
            [
                on(0, 1, 60),
                NoteEvent::MidiPitchBend {
                    timing: 64,
                    channel: 1,
                    value: 0.8,
                },
                off(256, 1, 60),
            ],
        );
        for (i, expected) in expected.iter().enumerate() {
            assert_eq!([output[0][i], output[1][i]], *expected);
        }
    }
}

// Only the standalone build exports a VST3 class. The embedded rack owns
// the host entry point and shares the same editor and saved parameter IDs.
#[cfg(feature = "vst3")]
#[test]
fn host_metadata_matches_the_compiled_variant_and_exposes_midi() {
    use crate::ultra::ColorDistortionUltra;
    assert_eq!(ColorDistortionUltra::VENDOR, "Mirror Prismals");
    if cfg!(feature = "midi-instrument") {
        assert_eq!(ColorDistortionUltra::NAME, "Color Distortion Original (midi)");
        assert_eq!(ColorDistortionUltra::VST3_CLASS_ID, *b"MiraClrUltraMid1");
    } else {
        assert_eq!(ColorDistortionUltra::NAME, "Color Distortion Original (audio)");
        assert_eq!(ColorDistortionUltra::VST3_CLASS_ID, *b"MiraClrUltraAud1");
    }
    assert_eq!(InterferenceFeedback::MIDI_INPUT, MidiConfig::MidiCCs);
    if cfg!(feature = "midi-instrument") {
        assert_eq!(InterferenceFeedback::NAME, "Color Distortion Original (midi)");
        assert_eq!(InterferenceFeedback::VST3_CLASS_ID, *b"MiraColorMidi001");
        assert!(InterferenceFeedback::VST3_SUBCATEGORIES.contains(&Vst3SubCategory::Instrument));
        assert!(InterferenceFeedback::AUDIO_IO_LAYOUTS
            .iter()
            .any(
                |layout| layout.main_input_channels.is_none() && !layout.aux_input_ports.is_empty()
            ));
    } else {
        assert_eq!(InterferenceFeedback::NAME, "Color Distortion Original (audio)");
        assert_eq!(InterferenceFeedback::VST3_CLASS_ID, *b"MiraColorDist001");
        assert!(InterferenceFeedback::VST3_SUBCATEGORIES.contains(&Vst3SubCategory::Fx));
        assert!(!InterferenceFeedback::VST3_SUBCATEGORIES.contains(&Vst3SubCategory::Instrument));
    }
    assert_ne!(*b"MiraColorMidi001", *b"MiraColorDist001");
}
