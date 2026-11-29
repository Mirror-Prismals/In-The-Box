//! Original whole-rack sounds. These are compositions, not engine factory patches.
use super::{configure, envelope, filter, lane, route, voice_envelope};
use crate::ultra_controls::{
    engine_target, HyacinthUltraControls, FM_TARGET_START, LFO_RATE_TARGET_START, RING_TARGET_START,
};
use hyacinth_dsp::{engines::Engine, graph};

fn model(c: &HyacinthUltraControls, index: usize, values: &[(&str, f32)]) {
    let engine = Engine::from_index(c.engine(index).engine.value() as usize);
    let specs = graph::specs(engine as usize);
    let parameters = c.engine(index).engines.floats(engine);
    for &(key, value) in values {
        let parameter = specs
            .iter()
            .position(|spec| spec.key == key)
            .expect("factory parameter exists");
        let spec = specs[parameter];
        assert!(
            f64::from(value) >= spec.lo - 0.0001 && f64::from(value) <= spec.hi + 0.0001,
            "{key} out of range"
        );
        configure(parameters[parameter], value);
    }
}
fn engine_route(
    c: &HyacinthUltraControls,
    row: usize,
    source: usize,
    index: usize,
    key: &str,
    amount: f32,
) {
    let engine = Engine::from_index(c.engine(index).engine.value() as usize);
    let parameter = graph::specs(engine as usize)
        .iter()
        .position(|spec| spec.key == key)
        .expect("factory modulation destination exists");
    let r = &c.routes[row];
    configure(&r.source, source as i32);
    configure(
        &r.engine_target,
        engine_target(index, engine, parameter).unwrap() as i32,
    );
    configure(&r.amount, amount);
}
fn lfo(
    c: &HyacinthUltraControls,
    index: usize,
    hz: f32,
    shape: i32,
    beats: Option<f32>,
    retrigger: bool,
) {
    let l = &c.lfos[index];
    configure(&l.hz, hz);
    configure(&l.shape, shape);
    configure(&l.retrigger, retrigger);
    if let Some(beats) = beats {
        configure(&l.sync, true);
        configure(&l.beats, beats);
    }
}
fn voices(c: &HyacinthUltraControls, counts: [i32; 3]) {
    for (index, count) in counts.into_iter().enumerate() {
        configure(&c.engine(index).voices, count);
    }
}

pub(super) fn felt_and_air(c: &HyacinthUltraControls) {
    lane(c, 0, Engine::Piano, 0.70, -0.08, 1);
    model(
        c,
        0,
        &[
            ("hammer", 0.22),
            ("stiffness", 0.32),
            ("coupling", 0.61),
            ("decay", 0.76),
            ("memory", 0.38),
            ("quantum", 0.17),
            ("room", 0.14),
            ("volume", 0.38),
        ],
    );
    lane(c, 1, Engine::Learning, 0.38, 0.19, 1);
    model(
        c,
        1,
        &[
            ("tension", 0.32),
            ("momentum", 0.58),
            ("curiosity", 0.31),
            ("color", 0.19),
            ("feedback", 0.35),
            ("speed", 4.8),
            ("lag", 0.25),
            ("mode", 1.),
            ("width", 0.58),
            ("detune", 6.),
            ("level", -20.),
        ],
    );
    lane(c, 2, Engine::Airtrace, 0.11, -0.35, 2);
    model(
        c,
        2,
        &[
            ("tune", 0.81),
            ("near", 0.26),
            ("sweep", 0.14),
            ("hold", 0.72),
            ("traffic", 0.19),
            ("level", 0.36),
            ("mode", 2.),
        ],
    );
    voices(c, [8, 8, 6]);
    configure(&c.master, 1.5);
    filter(c, 0, 2850., 0.16);
    filter(c, 1, 1050., 0.28);
    configure(&c.filters[1].kind, 1);
    envelope(c, 0, [0.004, 0.85, 0.25, 0.62]);
    envelope(c, 1, [0.22, 0.8, 0.69, 1.15]);
    envelope(c, 2, [0.07, 0.35, 0., 0.18]);
    envelope(c, 3, [0.005, 0.62, 0.18, 0.4]);
    voice_envelope(c, 0, 0, 0, 1.);
    voice_envelope(c, 1, 1, 1, 1.);
    voice_envelope(c, 2, 2, 2, 1.);
    route(c, 3, 4, 7, 0.39); // Felt strike opens the low-pass, then warms.
    lfo(c, 0, 0.19, 0, None, false);
    lfo(c, 1, 0.27, 1, None, false);
    route(c, 4, 5, 4, 0.29);
    engine_route(c, 5, 6, 1, "color", 0.12);
    route(c, 6, 2, FM_TARGET_START + 2, 0.28);
    engine_route(c, 7, 4, 0, "quantum", 0.18);
}

pub(super) fn forest_chimes(c: &HyacinthUltraControls) {
    lane(c, 0, Engine::Garden, 0.62, -0.25, 1);
    model(
        c,
        0,
        &[
            ("spread", 0.72),
            ("memory", 0.79),
            ("coupling", 0.14),
            ("select", 0.28),
            ("color", 0.43),
            ("motion", 0.08),
            ("width", 0.48),
            ("detune", 4.2),
            ("mode", 1.),
            ("level", -17.),
        ],
    );
    lane(c, 1, Engine::Airtrace, 0.20, 0.35, 2);
    model(
        c,
        1,
        &[
            ("tune", 0.72),
            ("near", 0.35),
            ("sweep", 0.12),
            ("hold", 0.15),
            ("traffic", 0.26),
            ("level", 0.22),
            ("mode", 1.),
        ],
    );
    lane(c, 2, Engine::Prism, 0.30, 0.05, 1);
    model(
        c,
        2,
        &[
            ("context", 0.24),
            ("focus", 0.86),
            ("depth", 0.59),
            ("feedback", 0.32),
            ("color", 0.57),
            ("motion", 0.14),
            ("width", 0.6),
            ("detune", 12.),
            ("head1", 0.),
            ("head3", 0.),
            ("mode", 2.),
            ("level", -19.),
        ],
    );
    voices(c, [8, 6, 8]);
    configure(&c.master, 1.7);
    filter(c, 0, 5400., 0.20);
    filter(c, 1, 1100., 0.45);
    configure(&c.filters[1].kind, 2);
    envelope(c, 0, [0.003, 1.2, 0.02, 1.4]);
    envelope(c, 1, [0.12, 0.48, 0., 0.72]);
    envelope(c, 2, [0.045, 0.9, 0.1, 1.3]);
    envelope(c, 3, [0., 0.19, 0., 0.1]);
    voice_envelope(c, 0, 0, 0, 1.);
    voice_envelope(c, 1, 1, 1, 1.);
    voice_envelope(c, 2, 2, 2, 1.);
    lfo(c, 0, 0.32, 4, Some(0.5), true);
    lfo(c, 1, 0.17, 0, None, false);
    lfo(c, 2, 0.23, 1, None, false);
    engine_route(c, 3, 5, 0, "select", 0.23);
    route(c, 4, 6, 7, 0.17);
    route(c, 5, 7, 6, 0.4);
    route(c, 6, 4, FM_TARGET_START + 2, 0.09);
    route(c, 7, 4, 9, 0.45);
    engine_route(c, 8, 6, 2, "color", -0.13);
    route(c, 9, 1, RING_TARGET_START + 4, 0.13);
}

pub(super) fn magnetic_glass(c: &HyacinthUltraControls) {
    lane(c, 0, Engine::Prism, 0.68, -0.12, 1);
    model(
        c,
        0,
        &[
            ("context", 0.78),
            ("focus", 0.44),
            ("depth", 0.83),
            ("feedback", 0.74),
            ("color", 0.73),
            ("motion", 0.05),
            ("width", 0.3),
            ("detune", 3.4),
            ("head0", 0.),
            ("mode", 3.),
            ("level", -20.),
        ],
    );
    lane(c, 1, Engine::Soliton, 0.23, 0.23, 2);
    model(
        c,
        1,
        &[
            ("height", 0.82),
            ("beta", 0.26),
            ("loss", 0.12),
            ("level", 0.19),
            ("pattern", 2.),
            ("pickup", 1.),
        ],
    );
    lane(c, 2, Engine::Learning, 0.12, -0.4, 1);
    model(
        c,
        2,
        &[
            ("tension", 0.78),
            ("momentum", 0.18),
            ("curiosity", 0.67),
            ("color", 0.73),
            ("feedback", 0.25),
            ("speed", 9.8),
            ("lag", 0.14),
            ("mode", 2.),
            ("width", 0.2),
            ("level", -10.),
        ],
    );
    voices(c, [6, 6, 6]);
    configure(&c.master, 1.3);
    filter(c, 0, 2700., 0.39);
    filter(c, 1, 1450., 0.31);
    configure(&c.filters[1].kind, 2);
    envelope(c, 0, [0.025, 0.75, 0.48, 1.1]);
    envelope(c, 1, [0.002, 0.36, 0.1, 0.45]);
    envelope(c, 2, [0.002, 0.42, 0.04, 0.35]);
    envelope(c, 3, [0.3, 0.85, 0.32, 0.6]);
    voice_envelope(c, 0, 0, 0, 1.);
    voice_envelope(c, 1, 1, 1, 1.);
    voice_envelope(c, 2, 2, 2, 1.);
    configure(&c.fm[4].depth, 0.16);
    route(c, 3, 3, FM_TARGET_START + 4, 0.37);
    route(c, 4, 4, RING_TARGET_START + 2, 0.43);
    route(c, 5, 1, 7, 0.34);
    lfo(c, 0, 0.43, 0, None, false);
    lfo(c, 1, 0.22, 1, None, false);
    route(c, 6, 5, 9, 0.28);
    engine_route(c, 7, 6, 0, "focus", 0.22);
    route(c, 8, 6, 4, 0.35);
}

pub(super) fn winter_canopy(c: &HyacinthUltraControls) {
    lane(c, 0, Engine::Snow, 0.38, -0.42, 1);
    model(
        c,
        0,
        &[
            ("mode", 1.),
            ("angle", 7.5),
            ("melt", 37.),
            ("attack", 0.12),
            ("release", 2.9),
            ("space", 8.),
            ("volume", 46.),
        ],
    );
    lane(c, 1, Engine::Loom, 0.47, 0.4, 2);
    model(
        c,
        1,
        &[
            ("bottleneck", 6.),
            ("skip", 0.77),
            ("color", 0.62),
            ("feedback", 0.27),
            ("rate", 0.23),
            ("fine", 0.85),
            ("middle", 0.43),
            ("coarse", 0.16),
            ("detail", 0.47),
            ("width", 0.8),
            ("detune", 8.5),
            ("mode", 1.),
            ("level", -20.),
        ],
    );
    lane(c, 2, Engine::Garden, 0.22, 0., 1);
    model(
        c,
        2,
        &[
            ("spread", 0.52),
            ("memory", 0.83),
            ("coupling", 0.62),
            ("select", 0.77),
            ("color", 0.22),
            ("motion", 0.04),
            ("width", 0.4),
            ("level", -23.),
        ],
    );
    voices(c, [4, 6, 6]);
    configure(&c.master, 1.5);
    filter(c, 0, 1900., 0.26);
    filter(c, 1, 4800., 0.18);
    envelope(c, 0, [0.58, 1.2, 0.56, 2.7]);
    envelope(c, 1, [1.3, 0.65, 0.82, 2.2]);
    envelope(c, 2, [0.025, 1.6, 0.08, 1.6]);
    envelope(c, 3, [2.4, 1.2, 0.6, 2.]);
    voice_envelope(c, 0, 0, 0, 1.);
    voice_envelope(c, 1, 1, 1, 1.);
    voice_envelope(c, 2, 2, 2, 1.);
    lfo(c, 0, 0.11, 0, None, false);
    lfo(c, 1, 0.073, 1, None, false);
    lfo(c, 2, 0.29, 0, None, false);
    route(c, 3, 5, 7, 0.24);
    route(c, 4, 6, 2, 0.32);
    route(c, 5, 6, 4, -0.32);
    route(c, 6, 4, 9, 0.29);
    engine_route(c, 7, 7, 1, "color", 0.15);
    route(c, 8, 4, RING_TARGET_START + 4, 0.16);
    route(c, 9, 5, FM_TARGET_START + 3, 0.028);
}

pub(super) fn after_the_ember(c: &HyacinthUltraControls) {
    lane(c, 0, Engine::Ember, 0.31, 0., 1);
    model(
        c,
        0,
        &[
            ("heat", 0.72),
            ("air", 0.36),
            ("water", 0.61),
            ("resin", 0.18),
            ("strength", 0.4),
            ("crackle", 0.17),
            ("hiss", 0.22),
            ("roar", 0.19),
            ("body", 0.82),
            ("ring", 0.77),
            ("tone", 0.38),
            ("space", 0.08),
            ("level", 0.36),
            ("material", 2.),
        ],
    );
    lane(c, 1, Engine::Contact, 0.18, -0.24, 2);
    model(
        c,
        1,
        &[
            ("depth", 0.85),
            ("pressure", 0.3),
            ("wear", 0.46),
            ("voltage", 0.38),
            ("resonance", 0.79),
            ("motion", 0.02),
            ("tone", 0.23),
            ("release", 0.72),
            ("space", 0.05),
            ("level", 0.28),
            ("material", 2.),
            ("drone", 1.),
        ],
    );
    lane(c, 2, Engine::Learning, 0.40, 0.18, 1);
    model(
        c,
        2,
        &[
            ("tension", 0.24),
            ("momentum", 0.63),
            ("curiosity", 0.49),
            ("color", 0.34),
            ("feedback", 0.27),
            ("speed", 5.7),
            ("lag", 0.4),
            ("mode", 3.),
            ("width", 0.35),
            ("level", -19.),
        ],
    );
    voices(c, [6, 6, 6]);
    configure(&c.master, 1.7);
    filter(c, 0, 1100., 0.23);
    filter(c, 1, 720., 0.41);
    configure(&c.filters[1].kind, 2);
    envelope(c, 0, [0.075, 1.25, 0.3, 1.8]);
    envelope(c, 1, [0.8, 1.4, 0.55, 2.2]);
    envelope(c, 2, [0.34, 0.85, 0.65, 1.7]);
    envelope(c, 3, [0.006, 0.7, 0.1, 0.5]);
    voice_envelope(c, 0, 0, 0, 1.);
    voice_envelope(c, 1, 1, 1, 1.);
    voice_envelope(c, 2, 2, 2, 1.);
    lfo(c, 0, 0.31, 1, Some(4.), false);
    lfo(c, 1, 0.17, 4, Some(1.), false);
    route(c, 3, 5, 7, 0.29);
    engine_route(c, 4, 6, 0, "air", 0.18);
    engine_route(c, 5, 5, 1, "pressure", 0.2);
    route(c, 6, 4, FM_TARGET_START + 4, 0.11);
    route(c, 7, 5, RING_TARGET_START + 3, 0.18);
    route(c, 8, 6, 6, 0.27);
}

pub(super) fn velvet_bass(c: &HyacinthUltraControls) {
    lane(c, 0, Engine::Learning, 0.83, 0., 1);
    model(
        c,
        0,
        &[
            ("tension", 0.57),
            ("momentum", 0.62),
            ("curiosity", 0.56),
            ("color", 0.51),
            ("feedback", 0.37),
            ("speed", 7.4),
            ("lag", 0.12),
            ("mode", 2.),
            ("width", 0.04),
            ("level", -13.),
        ],
    );
    lane(c, 1, Engine::Kick, 0.30, 0., 0);
    model(
        c,
        1,
        &[
            ("body", 1.),
            ("beater", 4.),
            ("size", 1.3),
            ("decay", 0.17),
            ("damp", 0.82),
            ("shape", 0.43),
            ("low", 0.81),
            ("air", 0.03),
            ("hard", 0.21),
            ("impact", 0.42),
            ("drop", 7.),
            ("fall", 0.018),
            ("tone", 0.3),
            ("level", -19.),
        ],
    );
    lane(c, 2, Engine::Garden, 0.24, 0., 2);
    model(
        c,
        2,
        &[
            ("spread", 0.23),
            ("memory", 0.43),
            ("coupling", 0.73),
            ("select", 0.31),
            ("color", 0.57),
            ("motion", 0.01),
            ("width", 0.1),
            ("detune", 0.),
            ("mode", 3.),
            ("level", -14.),
        ],
    );
    voices(c, [1, 1, 1]);
    configure(&c.master, 0.45);
    filter(c, 0, 430., 0.36);
    filter(c, 1, 970., 0.43);
    configure(&c.filters[1].kind, 2);
    envelope(c, 0, [0.004, 0.26, 0.61, 0.16]);
    envelope(c, 1, [0., 0.082, 0., 0.035]);
    envelope(c, 2, [0.014, 0.23, 0.05, 0.12]);
    envelope(c, 3, [0., 0.16, 0., 0.09]);
    voice_envelope(c, 0, 0, 0, 1.);
    voice_envelope(c, 1, 1, 1, 1.);
    voice_envelope(c, 2, 2, 2, 1.);
    route(c, 3, 4, 7, 0.6);
    configure(&c.fm[4].depth, 0.28);
    route(c, 4, 4, FM_TARGET_START + 4, 0.57);
    route(c, 5, 3, 9, 0.47);
    lfo(c, 0, 1., 1, Some(0.5), true);
    lfo(c, 1, 0.31, 0, None, false);
    route(c, 6, 5, 7, 0.09);
    engine_route(c, 7, 6, 0, "color", 0.11);
    route(c, 8, 4, LFO_RATE_TARGET_START, 0.34);
}

pub(super) fn prism_pluck(c: &HyacinthUltraControls) {
    lane(c, 0, Engine::Prism, 0.63, -0.27, 1);
    model(
        c,
        0,
        &[
            ("context", 0.18),
            ("focus", 0.88),
            ("depth", 0.71),
            ("feedback", 0.37),
            ("color", 0.61),
            ("motion", 0.05),
            ("width", 0.41),
            ("detune", 2.4),
            ("head2", 0.),
            ("head3", 0.),
            ("mode", 2.),
            ("level", -16.),
        ],
    );
    lane(c, 1, Engine::Learning, 0.38, 0.35, 2);
    model(
        c,
        1,
        &[
            ("tension", 0.83),
            ("momentum", 0.29),
            ("curiosity", 0.78),
            ("color", 0.69),
            ("feedback", 0.15),
            ("speed", 11.7),
            ("lag", 0.12),
            ("mode", 2.),
            ("width", 0.66),
            ("detune", 6.),
            ("level", -18.),
        ],
    );
    lane(c, 2, Engine::Kick, 0.20, 0.05, 1);
    model(
        c,
        2,
        &[
            ("body", 3.),
            ("beater", 2.),
            ("size", 0.63),
            ("decay", 0.17),
            ("damp", 0.74),
            ("hard", 0.61),
            ("impact", 0.35),
            ("drop", 2.),
            ("fall", 0.014),
            ("tone", 0.88),
            ("level", -19.),
        ],
    );
    voices(c, [8, 8, 4]);
    configure(&c.master, 1.75);
    filter(c, 0, 1650., 0.32);
    filter(c, 1, 3300., 0.19);
    configure(&c.filters[1].kind, 1);
    envelope(c, 0, [0.001, 0.38, 0.02, 0.72]);
    envelope(c, 1, [0.13, 0.64, 0.08, 1.]);
    envelope(c, 2, [0., 0.044, 0., 0.028]);
    envelope(c, 3, [0., 0.12, 0.03, 0.15]);
    voice_envelope(c, 0, 0, 0, 1.);
    voice_envelope(c, 1, 1, 1, 1.);
    voice_envelope(c, 2, 2, 2, 1.);
    route(c, 3, 1, 7, 0.66);
    route(c, 4, 4, FM_TARGET_START + 4, 0.23);
    route(c, 5, 2, FM_TARGET_START + 2, 0.045);
    lfo(c, 0, 0.65, 0, Some(1.5), false);
    lfo(c, 1, 0.28, 1, None, false);
    route(c, 6, 5, 4, 0.32);
    engine_route(c, 7, 6, 0, "context", 0.13);
    route(c, 8, 2, RING_TARGET_START + 2, 0.13);
}

pub(super) fn glass_keys(c: &HyacinthUltraControls) {
    lane(c, 0, Engine::Piano, 0.54, -0.18, 1);
    model(
        c,
        0,
        &[
            ("hammer", 0.61),
            ("stiffness", 0.77),
            ("coupling", 0.33),
            ("decay", 0.44),
            ("memory", 0.27),
            ("quantum", 0.41),
            ("room", 0.12),
            ("volume", 0.38),
        ],
    );
    lane(c, 1, Engine::Garden, 0.54, 0.24, 2);
    model(
        c,
        1,
        &[
            ("spread", 0.67),
            ("memory", 0.79),
            ("coupling", 0.12),
            ("select", 0.59),
            ("color", 0.65),
            ("motion", 0.03),
            ("width", 0.38),
            ("detune", 3.2),
            ("mode", 2.),
            ("level", -16.),
        ],
    );
    lane(c, 2, Engine::Loom, 0.18, 0., 1);
    model(
        c,
        2,
        &[
            ("bottleneck", 3.),
            ("skip", 0.28),
            ("color", 0.72),
            ("feedback", 0.17),
            ("rate", 0.42),
            ("fine", 0.89),
            ("middle", 0.41),
            ("coarse", 0.19),
            ("detail", 0.73),
            ("width", 0.35),
            ("level", -15.),
        ],
    );
    voices(c, [8, 8, 8]);
    configure(&c.master, 1.75);
    filter(c, 0, 6900., 0.16);
    filter(c, 1, 3100., 0.34);
    configure(&c.filters[1].kind, 2);
    envelope(c, 0, [0.001, 0.78, 0.04, 0.45]);
    envelope(c, 1, [0.019, 1.4, 0.13, 1.45]);
    envelope(c, 2, [0.002, 0.19, 0., 0.08]);
    envelope(c, 3, [0.001, 0.44, 0.01, 0.18]);
    voice_envelope(c, 0, 0, 0, 1.);
    voice_envelope(c, 1, 1, 1, 1.);
    voice_envelope(c, 2, 2, 2, 1.);
    configure(&c.fm[5].depth, 0.07);
    route(c, 3, 3, FM_TARGET_START + 5, 0.2);
    route(c, 4, 4, 9, 0.36);
    lfo(c, 0, 0.15, 0, None, false);
    lfo(c, 1, 0.28, 1, None, false);
    engine_route(c, 5, 5, 1, "select", 0.16);
    route(c, 6, 6, 4, 0.24);
    engine_route(c, 7, 4, 0, "quantum", 0.24);
    route(c, 8, 4, RING_TARGET_START + 4, 0.11);
}

pub(super) fn neon_drift(c: &HyacinthUltraControls) {
    lane(c, 0, Engine::Loom, 0.44, -0.37, 1);
    model(
        c,
        0,
        &[
            ("bottleneck", 5.),
            ("skip", 0.78),
            ("color", 0.53),
            ("feedback", 0.61),
            ("rate", 0.29),
            ("fine", 0.71),
            ("middle", 0.33),
            ("coarse", 0.84),
            ("detail", 0.42),
            ("motion", 0.06),
            ("width", 0.8),
            ("detune", 11.),
            ("mode", 3.),
            ("level", -21.),
        ],
    );
    lane(c, 1, Engine::Learning, 0.48, 0.33, 2);
    model(
        c,
        1,
        &[
            ("tension", 0.26),
            ("momentum", 0.71),
            ("curiosity", 0.64),
            ("color", 0.46),
            ("feedback", 0.57),
            ("speed", 4.3),
            ("lag", 0.16),
            ("mode", 3.),
            ("width", 0.68),
            ("detune", 8.),
            ("level", -18.),
        ],
    );
    lane(c, 2, Engine::Garden, 0.28, 0., 1);
    model(
        c,
        2,
        &[
            ("spread", 0.81),
            ("memory", 0.68),
            ("coupling", 0.69),
            ("select", 0.71),
            ("color", 0.27),
            ("motion", 0.08),
            ("width", 0.5),
            ("detune", 17.),
            ("mode", 1.),
            ("level", -21.),
        ],
    );
    voices(c, [6, 6, 6]);
    configure(&c.master, 1.4);
    filter(c, 0, 1200., 0.22);
    filter(c, 1, 2100., 0.37);
    envelope(c, 0, [0.43, 1.6, 0.73, 2.]);
    envelope(c, 1, [1.1, 0.76, 0.61, 1.65]);
    envelope(c, 2, [1.8, 0.84, 0.8, 2.6]);
    envelope(c, 3, [2.2, 1.4, 0.65, 1.8]);
    voice_envelope(c, 0, 0, 0, 1.);
    voice_envelope(c, 1, 1, 1, 1.);
    voice_envelope(c, 2, 2, 2, 1.);
    lfo(c, 0, 0.13, 0, None, false);
    lfo(c, 1, 0.19, 1, None, false);
    lfo(c, 2, 0.31, 0, Some(4.), false);
    route(c, 3, 5, 7, 0.31);
    route(c, 4, 6, 9, -0.25);
    route(c, 5, 7, 2, 0.32);
    route(c, 6, 7, 4, -0.32);
    engine_route(c, 7, 6, 0, "skip", 0.16);
    engine_route(c, 8, 5, 1, "curiosity", 0.14);
    route(c, 9, 4, FM_TARGET_START + 2, 0.13);
    route(c, 10, 6, RING_TARGET_START + 4, 0.11);
}

pub(super) fn feral_circuit(c: &HyacinthUltraControls) {
    lane(c, 0, Engine::Learning, 0.60, 0., 1);
    model(
        c,
        0,
        &[
            ("tension", 0.41),
            ("momentum", 0.73),
            ("curiosity", 0.84),
            ("color", 0.72),
            ("feedback", 0.53),
            ("speed", 13.2),
            ("lag", 0.11),
            ("mode", 3.),
            ("width", 0.28),
            ("detune", 3.),
            ("level", -15.),
            ("explore", 1.),
        ],
    );
    lane(c, 1, Engine::Prism, 0.26, -0.18, 2);
    model(
        c,
        1,
        &[
            ("context", 0.42),
            ("focus", 0.76),
            ("depth", 0.88),
            ("feedback", 0.6),
            ("color", 0.87),
            ("width", 0.34),
            ("detune", 4.),
            ("mode", 3.),
            ("level", -14.),
        ],
    );
    lane(c, 2, Engine::Soliton, 0.19, 0.2, 1);
    model(
        c,
        2,
        &[
            ("height", 1.02),
            ("beta", 0.78),
            ("loss", 0.035),
            ("pattern", 1.),
            ("pickup", 1.),
            ("level", 0.16),
        ],
    );
    voices(c, [1, 1, 1]);
    configure(&c.master, 0.85);
    filter(c, 0, 1200., 0.47);
    filter(c, 1, 1750., 0.36);
    configure(&c.filters[1].kind, 2);
    envelope(c, 0, [0.003, 0.55, 0.76, 0.26]);
    envelope(c, 1, [0.001, 0.23, 0.12, 0.16]);
    envelope(c, 2, [0.018, 0.31, 0.36, 0.23]);
    envelope(c, 3, [0., 0.54, 0.05, 0.21]);
    voice_envelope(c, 0, 0, 0, 1.);
    voice_envelope(c, 1, 1, 1, 1.);
    voice_envelope(c, 2, 2, 2, 1.);
    configure(&c.fm[2].depth, 0.17);
    configure(&c.ring[4].depth, 0.13);
    route(c, 3, 4, FM_TARGET_START + 2, 0.45);
    route(c, 4, 4, 7, 0.46);
    route(c, 5, 3, FM_TARGET_START + 5, 0.23);
    lfo(c, 0, 1., 1, Some(0.5), true);
    lfo(c, 1, 0.31, 4, Some(0.25), true);
    lfo(c, 2, 0.8, 0, None, false);
    route(c, 6, 5, 7, 0.18);
    route(c, 7, 6, RING_TARGET_START + 4, 0.32);
    engine_route(c, 8, 6, 1, "focus", 0.19);
    route(c, 9, 4, LFO_RATE_TARGET_START, 0.73);
    route(c, 10, 7, 4, 0.21);
}
