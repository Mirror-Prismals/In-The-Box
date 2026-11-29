use ifs_dsp::{Params, Processor, Source};

#[test]
fn matches_original_javascript_across_rates_channels_and_parameter_sweeps() {
    let mut processor = Processor::new(48_000.0);
    let mut previous_case = usize::MAX;
    let mut worst_error = 0.0_f32;
    for (line_number, line) in include_str!("golden.csv").lines().enumerate().skip(1) {
        let values: Vec<f64> = line.split(',').map(|s| s.parse().unwrap()).collect();
        let case = values[0] as usize;
        if case != previous_case {
            processor = Processor::new(values[1]);
            previous_case = case;
        }
        let params = Params {
            feedback: values[4],
            rate: values[5],
            wet: values[6],
            gain: values[7],
            cnot: values[8] != 0.0,
            source: match values[9] as u8 {
                1 => Source::Left,
                2 => Source::Right,
                3 => Source::Side,
                _ => Source::Mid,
            },
        };
        let actual = processor.process_sample(values[2] as f32, values[3] as f32, &params);
        for channel in 0..2 {
            let error = (actual[channel] - values[10 + channel] as f32).abs();
            worst_error = worst_error.max(error);
            assert!(
                error < 1e-6,
                "reference frame {line_number}, case {case}, channel {channel}, difference {error}"
            );
        }
    }
    eprintln!("Maximum absolute JS/Rust output difference: {worst_error}");
}
