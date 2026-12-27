//! Automation and modulation IDs are per design so a route to Arc breakdown
//! can never start changing e.g. Quench ignition when switching filter types.
use crate::circuit::{self, Field, DESIGNS, WIDTH};
use nih_plug::prelude::*;
use std::sync::Arc;

// Preserve both the original spectral destinations and the Circuit 2050 IDs.
pub const START: usize = crate::ultra_params::SPECTRAL_END;
pub const PER_BANK: usize = circuit::COUNT * WIDTH;
pub const END: usize = START + 2 * PER_BANK;
pub fn first(bank: usize, design: usize) -> usize {
    START + bank * PER_BANK + design * WIDTH
}
pub fn target_value(index: usize) -> i32 {
    if (START..END).contains(&index) {
        (index - START + 1) as i32
    } else {
        0
    }
}
pub fn target_label(index: usize) -> String {
    if let Some(name) = crate::ultra_params::TARGET_LABELS.get(index) {
        return (*name).into();
    }
    if (crate::ultra_params::SPECTRAL_START..START).contains(&index) {
        return SPECTRAL_LABELS[index - crate::ultra_params::SPECTRAL_START].into();
    }
    if (START..END).contains(&index) {
        let id = index - START;
        let design = &DESIGNS[id % PER_BANK / WIDTH];
        if let Some(field) = design.fields.get(id % WIDTH) {
            return format!(
                "Filter {} / {} / {}",
                ["A", "B"][id / PER_BANK],
                design.name,
                field.name
            );
        }
    }
    use crate::ultra_params::{FILTER_WET_START, PITCH_BEND_START, RING_RATE_START, FM_SINE_START, TARGET_END};
    if (FM_SINE_START..TARGET_END).contains(&index) {
        let slot = index - FM_SINE_START;
        return format!("{} FM {}", ['A', 'B', 'C'][slot / 2], ["amount", "sine rate"][slot % 2]);
    }
    if (FILTER_WET_START..FM_SINE_START).contains(&index) {
        return format!("Filter {} Dry / Wet", ['A', 'B'][index - FILTER_WET_START]);
    }
    if (PITCH_BEND_START..FILTER_WET_START).contains(&index) {
        return format!("{} Pitch Bend", ['A', 'B', 'C'][index - PITCH_BEND_START]);
    }
    if (RING_RATE_START..PITCH_BEND_START).contains(&index) {
        return format!("{} Ring rate", ['A', 'B', 'C'][index - RING_RATE_START]);
    }
    "Unassigned".into()
}

const SPECTRAL_LABELS: [&str; 72] = [
    "Filter A / Surprise / Focus",
    "Filter A / Surprise / Expectation",
    "Filter A / Surprise / Strictness",
    "Filter A / Surprise / Learning",
    "Filter A / Surprise / Memory",
    "Filter A / Surprise / Forgetting",
    "Filter A / Surprise / Recurrence",
    "Filter A / Surprise / Mix",
    "Filter A / Surprise / Trim",
    "Filter A / Thermal / Temperature",
    "Filter A / Thermal / Pressure",
    "Filter A / Thermal / Viscosity",
    "Filter A / Thermal / Crystal",
    "Filter A / Thermal / Lattice",
    "Filter A / Thermal / Turbulence",
    "Filter A / Thermal / Ionization",
    "Filter A / Thermal / Mix",
    "Filter A / Thermal / Trim",
    "Filter A / Gravity / Center",
    "Filter A / Gravity / Gravity",
    "Filter A / Gravity / Horizon",
    "Filter A / Gravity / Inertia",
    "Filter A / Gravity / Mass",
    "Filter A / Gravity / Transients",
    "Filter A / Gravity / Mix",
    "Filter A / Gravity / Trim",
    "Filter A / Gravity / Reserved",
    "Filter A / Temporal / Density",
    "Filter A / Temporal / Dispersion",
    "Filter A / Temporal / Curvature",
    "Filter A / Temporal / Compression",
    "Filter A / Temporal / Recombine",
    "Filter A / Temporal / Tide",
    "Filter A / Temporal / Rate",
    "Filter A / Temporal / Mix",
    "Filter A / Temporal / Trim",
    "Filter B / Surprise / Focus",
    "Filter B / Surprise / Expectation",
    "Filter B / Surprise / Strictness",
    "Filter B / Surprise / Learning",
    "Filter B / Surprise / Memory",
    "Filter B / Surprise / Forgetting",
    "Filter B / Surprise / Recurrence",
    "Filter B / Surprise / Mix",
    "Filter B / Surprise / Trim",
    "Filter B / Thermal / Temperature",
    "Filter B / Thermal / Pressure",
    "Filter B / Thermal / Viscosity",
    "Filter B / Thermal / Crystal",
    "Filter B / Thermal / Lattice",
    "Filter B / Thermal / Turbulence",
    "Filter B / Thermal / Ionization",
    "Filter B / Thermal / Mix",
    "Filter B / Thermal / Trim",
    "Filter B / Gravity / Center",
    "Filter B / Gravity / Gravity",
    "Filter B / Gravity / Horizon",
    "Filter B / Gravity / Inertia",
    "Filter B / Gravity / Mass",
    "Filter B / Gravity / Transients",
    "Filter B / Gravity / Mix",
    "Filter B / Gravity / Trim",
    "Filter B / Gravity / Reserved",
    "Filter B / Temporal / Density",
    "Filter B / Temporal / Dispersion",
    "Filter B / Temporal / Curvature",
    "Filter B / Temporal / Compression",
    "Filter B / Temporal / Recombine",
    "Filter B / Temporal / Tide",
    "Filter B / Temporal / Rate",
    "Filter B / Temporal / Mix",
    "Filter B / Temporal / Trim",
];

#[derive(Params)]
pub struct Control {
    #[id = "circuit_value"]
    pub value: FloatParam,
}

#[derive(Params)]
pub struct Bank {
    #[nested(array)]
    pub controls: Vec<Control>,
}
impl Bank {
    pub fn new(i: usize) -> Self {
        let design = &DESIGNS[i];
        let controls = design
            .fields
            .iter()
            .zip(design.patches[0].values)
            .map(|(field, &default)| {
                let Field { min, max, .. } = *field;
                let range = if field.log || field.unit == "time" {
                    FloatRange::Skewed {
                        min,
                        max,
                        factor: FloatRange::skew_factor(-2.),
                    }
                } else {
                    FloatRange::Linear { min, max }
                };
                let value =
                    FloatParam::new(format!("{} {}", design.name, field.name), default, range)
                        .with_value_to_string(Arc::new(move |v| format_value(field, v)));
                Control { value }
            })
            .collect();
        Self { controls }
    }
    pub fn read(&self, offsets: &[f32], oversample: bool) -> circuit::Settings {
        let mut values = [0.; WIDTH];
        for (j, ctrl) in self.controls.iter().enumerate() {
            let p = &ctrl.value;
            let offset = offsets[j];
            values[j] = if offset == 0. {
                p.value()
            } else {
                p.preview_plain((p.modulated_normalized_value() + offset).clamp(0., 1.))
            };
        }
        circuit::Settings { values, oversample }
    }
}
pub fn format_value(field: &Field, v: f32) -> String {
    match field.unit {
        "log" => format!("{v:.0} Hz"),
        "time" => format!("{:.2} ms", v * 1000.),
        "voltage" => format!("{v:.3} V"),
        "semitone" => format!("{v:+.2} st"),
        "db" => format!("{v:+.1} dB"),
        "percent" | "balance" | "response" => format!("{:.1}%", 100. * v),
        "signed" | "flow" => format!("{:+.1}%", 100. * v),
        _ => format!("{v:.2}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_design_has_independent_modulation_and_automation() {
        let c = crate::UltraControls::default();
        let ids = c.param_map();
        let route = &c.routes[0];
        assert_eq!(route.target.preview_plain(1.), 38);
        assert!(ids.iter().any(|(id, _, _)| id == "filter_surprise_1"));
        assert!(ids.iter().any(|(id, _, _)| id == "mod_spectral_target_1"));
        assert!(ids.iter().any(|(id, _, _)| id == "circuit_value_1_10_2"));
        for i in 0..2 {
            let f = &c.filters[i];
            for (k, d) in DESIGNS.iter().enumerate() {
                unsafe {
                    f.circuit
                        .as_ptr()
                        .set_normalized_value(f.circuit.preview_normalized(k as i32 + 1));
                }
                for j in 0..d.fields.len() {
                    let target = first(i, k) + j;
                    let p = &f.banks[k].controls[j].value;
                    assert!(c.modulation_target_available(target));
                    let setter = &route.circuit_target;
                    unsafe {
                        setter
                            .as_ptr()
                            .set_normalized_value(setter.preview_normalized(target_value(target)));
                    }
                    assert_eq!(route.target_index(), target);
                    let mut offsets = [0.; WIDTH];
                    offsets[j] = 0.3;
                    let cfg = f.banks[k].read(&offsets, true);
                    assert_eq!(
                        cfg.values[j],
                        p.preview_plain((p.modulated_normalized_value() + 0.3).min(1.))
                    );
                    assert_eq!(p.value(), d.patches[0].values[j]);
                }
            }
        }
        assert!((72..144).all(|i| !c.modulation_target_available(i)));
    }
}
