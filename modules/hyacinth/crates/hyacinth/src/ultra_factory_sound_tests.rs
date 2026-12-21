use super::*;
use crate::{
    ultra_controls::{FM_TARGET_START, RING_TARGET_START},
    DisplayState, EmbeddedHyacinthUltra,
};
use std::sync::Arc;

fn render(c: HyacinthUltraControls, length_ms: usize, hold_ms: usize, note: u8) -> Vec<[f32; 2]> {
    let mut synth = EmbeddedHyacinthUltra::new(
        Arc::new(c),
        std::array::from_fn(|_| Arc::new(DisplayState::default())),
        48_000.,
        true,
        256,
    )
    .unwrap();
    let latency = synth.latency_samples() as usize;
    let mut out = Vec::with_capacity(length_ms * 48);
    for frame in 0..latency + length_ms * 48 {
        if frame % 256 == 0 {
            synth.begin_block(120.);
        }
        if frame == 0 {
            synth.event(NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note,
                velocity: 0.8,
            });
        }
        if frame == hold_ms * 48 {
            synth.event(NoteEvent::NoteOff {
                timing: 0,
                voice_id: None,
                channel: 0,
                note,
                velocity: 0.,
            });
        }
        let stereo = synth.frame();
        assert!(
            stereo.into_iter().all(|x| x.is_finite() && x.abs() < 1.),
            "unbounded factory audio"
        );
        if frame >= latency {
            out.push(stereo);
        }
    }
    out
}
fn energy(audio: &[[f32; 2]]) -> f64 {
    audio.iter().flatten().map(|x| f64::from(*x).powi(2)).sum()
}
fn difference(a: &[[f32; 2]], b: &[[f32; 2]]) -> f64 {
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .map(|(a, b)| f64::from(a - b).powi(2))
        .sum::<f64>()
        / energy(a).max(1e-20)
}
#[test]
fn musical_factory_presets_have_audible_processing_and_native_amp_tails() {
    let mut failures = Vec::new();
    for index in [1, 2, 3, 4, 5, 7, 8, 9, 10, 11] {
        let note = if index == 7 { 43 } else { 60 };
        let baseline = render(configured_factory(index), 3000, 2600, note);
        let no_filters = configured_factory(index);
        for f in &no_filters.filters {
            configure(&f.enabled, false);
        }
        let dry = render(no_filters, 3000, 2600, note);
        let no_lfos = configured_factory(index);
        for r in &no_lfos.routes {
            if r.source.value() >= 5 {
                configure(&r.source, 0);
            }
        }
        let static_sound = render(no_lfos, 3000, 2600, note);
        let no_cross_mod = configured_factory(index);
        for f in &no_cross_mod.fm {
            configure(&f.depth, 0.);
        }
        for r in &no_cross_mod.ring {
            configure(&r.depth, 0.);
        }
        for r in &no_cross_mod.routes {
            if (FM_TARGET_START..RING_TARGET_START + 6).contains(&(r.target.value() as usize)) {
                configure(&r.source, 0);
            }
        }
        let uncoupled = render(no_cross_mod, 3000, 2600, note);
        let filtering = difference(&baseline, &dry);
        let movement = difference(&baseline, &static_sound);
        let coupling = difference(&baseline, &uncoupled);
        eprintln!(
            "{}: filter={filtering:.5}, LFO={movement:.5}, cross-mod={coupling:.5}",
            FACTORY[index].0
        );
        for (ok, message) in [
            (energy(&baseline) > 0.01, "silent"),
            (filtering > 0.001, "filters ineffective"),
            (movement > 0.0001, "LFO ineffective"),
            (coupling > 0.00005, "cross-modulation ineffective"),
        ] {
            if !ok {
                failures.push(format!("{}: {message}", FACTORY[index].0));
            }
        }
        let tail = render(configured_factory(index), 7500, 3000, note);
        if energy(&tail[3010 * 48..3040 * 48]) <= 1e-6 {
            failures.push(format!("{} cuts off at key-up", FACTORY[index].0));
        }
        if energy(&tail[7400 * 48..]) >= 1e-6 {
            failures.push(format!("{} doesn't settle", FACTORY[index].0));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("; "));
}

#[test]
fn pneuma_embedded_parameters_and_modulation_reach_the_audio(){
    let controls=||{let c=HyacinthUltraControls::default();for osc in &c.oscillators{configure(&osc.enabled,false);}lane(&c,0,Engine::Pneuma,0.7,0.,0);c};
    let baseline=render(controls(),500,350,60);
    assert!(baseline.iter().flatten().all(|x|x.is_finite()));assert!(energy(&baseline)>1e-5);
    let changed=controls();configure(&changed.engine(0).engines.pneuma.pressure_pa,320.);
    let higher_pressure=render(changed,500,350,60);
    assert!(difference(&baseline,&higher_pressure)>0.01);
    let modulated=controls();let r=&modulated.routes[0];
    configure(&r.source,5);configure(&r.engine_target,crate::ultra_controls::engine_target(0,Engine::Pneuma,5).unwrap() as i32);configure(&r.amount,0.8);
    let moving=render(modulated,500,350,60);assert!(difference(&baseline,&moving)>1e-5);
    assert!(baseline[450*48..].iter().all(|frame|frame.iter().all(|x|x.abs()<1e-6)));
}

#[test]
fn quadrature_midi_and_phase_modulation_reach_the_embedded_audio(){
    let controls=||{let c=HyacinthUltraControls::default();for osc in &c.oscillators{configure(&osc.enabled,false);}lane(&c,0,Engine::Quadrature,0.7,0.,0);c};
    let baseline=render(controls(),700,350,60);assert!(energy(&baseline)>1e-5);
    let modulated=controls();let r=&modulated.routes[0];configure(&r.source,5);configure(&r.engine_target,crate::ultra_controls::engine_target(0,Engine::Quadrature,0).unwrap()as i32);configure(&r.amount,0.25);
    let moving=render(modulated,700,350,60);assert!(difference(&baseline,&moving)>0.001);
    let shaped=controls();let r=&shaped.routes[0];configure(&r.source,1);configure(&r.engine_target,crate::ultra_controls::engine_target(0,Engine::Quadrature,10).unwrap()as i32);configure(&r.amount,1.);
    assert!(crate::ultra_modulation::ModulationConfig::from_controls(&shaped).voice_amps[0].is_none());
    let envelope=render(shaped,700,350,60);assert!(energy(&envelope)>1e-5);
    assert!(envelope[650*48..].iter().flatten().all(|x|x.abs()<1e-6));
}
