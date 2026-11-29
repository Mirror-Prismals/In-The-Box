//! Exercise the actual worker audio, not just the modulation-table arithmetic.
use super::*;
use nih_plug::prelude::*;

const ON: usize = 2048;
const OFF: usize = 18048;
const FRAMES: usize = 44000;

fn set<P: Param>(parameter: &P, value: P::Plain) {
    unsafe {
        parameter
            .as_ptr()
            .set_normalized_value(parameter.preview_normalized(value));
    }
}

fn render(
    target: Option<usize>,
    base: f32,
    engine: hyacinth_dsp::engines::Engine,
) -> (
    Vec<f32>,
    usize,
    Arc<HyacinthUltraControls>,
    Arc<DisplayState>,
) {
    render_voices(target, base, engine, 4)
}

fn render_voices(
    target: Option<usize>,
    base: f32,
    engine: hyacinth_dsp::engines::Engine,
    voices: i32,
) -> (
    Vec<f32>,
    usize,
    Arc<HyacinthUltraControls>,
    Arc<DisplayState>,
) {
    let controls = Arc::<HyacinthUltraControls>::default();
    set(&controls.engine(0).engine, engine as i32);
    set(&controls.engine(0).voices, voices);
    set(&controls.envelopes[0].attack, 0.080);
    set(&controls.envelopes[0].decay, 0.080);
    set(&controls.envelopes[0].sustain, 0.5);
    set(&controls.envelopes[0].release, 0.4);
    if let Some(target) = target {
        set(&controls.routes[0].source, 1);
        set(&controls.routes[0].target, target as i32);
        set(&controls.routes[0].amount, 1.0);
        if target == MASTER_TARGET {
            set(&controls.master, base);
        } else {
            set(&controls.oscillators[0].level, base);
        }
    }
    let display = Arc::<DisplayState>::default();
    let mut rack = EmbeddedHyacinthUltra::new(
        controls.clone(),
        [display.clone(), Arc::default(), Arc::default()],
        48_000.,
        true,
        128,
    )
    .unwrap();
    let delay = rack.latency_samples() as usize;
    let mut output = Vec::with_capacity(FRAMES);
    for frame in 0..FRAMES {
        if frame % 128 == 0 {
            rack.begin_block(120.);
        }
        if frame == ON {
            rack.event(NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note: 69,
                velocity: 0.8,
            });
        }
        if target.is_some() && frame == OFF {
            rack.event(NoteEvent::NoteOff {
                timing: 0,
                voice_id: None,
                channel: 0,
                note: 69,
                velocity: 0.,
            });
        }
        output.push(rack.frame()[0]);
    }
    assert_eq!(rack.underrun_count(), 0);
    assert!(output.iter().all(|x| x.is_finite()));
    (output, delay, controls, display)
}

fn rms(signal: &[f32], start: usize, length: usize) -> f64 {
    (signal[start..start + length]
        .iter()
        .map(|x| f64::from(*x).powi(2))
        .sum::<f64>()
        / length as f64)
        .sqrt()
}

#[test]
fn master_envelope_opens_zero_fader_and_preserves_full_midi_release() {
    use hyacinth_dsp::engines::Engine;
    let (reference, delay, _, _) = render(None, 1., Engine::Learning);
    for base in [0., 1.] {
        let (audio, _, controls, display) = render(Some(MASTER_TARGET), base, Engine::Learning);
        let relative =
            |start| rms(&audio, start + delay, 1200) / rms(&reference, start + delay, 1200);
        assert!(rms(&audio, 0, ON) < 1e-9);
        let attack = relative(ON + 300);
        let sustain = relative(ON + 11_000);
        let release = relative(OFF + 8_000);
        assert!(attack > 0.02 && attack < 0.35, "attack={attack}");
        assert!((0.49..0.51).contains(&sustain), "sustain={sustain}");
        assert!((0.24..0.31).contains(&release), "release={release}");
        assert!(rms(&audio, OFF + delay + 20_000, 1200) < 1e-8);
        assert_eq!(
            controls.master.value(),
            base,
            "modulation must not write the saved fader"
        );
        assert_eq!(
            f32::from_bits(display.ultra_master_level.load(Ordering::Relaxed)),
            0.
        );
    }
}

#[test]
fn oscillator_mixer_envelope_also_opens_zero_and_keeps_its_release() {
    use hyacinth_dsp::engines::Engine;
    let (reference, delay, _, _) = render(None, 1., Engine::Learning);
    let (audio, _, controls, _) = render(Some(1), 0., Engine::Learning);
    let release = rms(&audio, OFF + delay + 8000, 1200) / rms(&reference, OFF + delay + 8000, 1200);
    assert!((0.24..0.31).contains(&release), "release={release}");
    assert_eq!(controls.oscillators[0].level.value(), 0.);
}

#[test]
fn master_envelope_preserves_a_linear_output_engines_release() {
    use hyacinth_dsp::engines::Engine;
    let (reference, delay, _, _) = render(None, 1., Engine::Memory);
    let (audio, _, _, _) = render(Some(MASTER_TARGET), 0., Engine::Memory);
    let release = rms(&audio, OFF + delay + 8000, 1200) / rms(&reference, OFF + delay + 8000, 1200);
    assert!(
        (0.24..0.31).contains(&release),
        "linear engine release={release}"
    );
}

#[test]
fn master_envelope_releases_in_native_voice_mode_too() {
    use hyacinth_dsp::engines::Engine;
    let (reference, delay, _, _) = render_voices(None, 1., Engine::Learning, 0);
    let (audio, _, controls, _) = render_voices(Some(MASTER_TARGET), 0., Engine::Learning, 0);
    let release = rms(&audio, OFF + delay + 8000, 1200) / rms(&reference, OFF + delay + 8000, 1200);
    assert!(
        (0.24..0.31).contains(&release),
        "native mode release={release}"
    );
    assert_eq!(controls.engine(0).voices.value(), 0);
}
