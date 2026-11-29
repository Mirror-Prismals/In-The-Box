use realtape_dsp::{AutomationLane, AutomationPoint, Processor};
#[test]
fn matches_actual_cpp_vst_processor_with_automation() {
    let bytes = include_bytes!("fixtures/processor-014.f64le");
    for (r, fs) in [48000., 96000.].into_iter().enumerate() {
        let mut p = Processor::new(fs).unwrap();
        let mut max = 0f64;
        for block in 0..4 {
            let mut left = [0.; 1024];
            let mut right = [0.; 1024];
            let mut out_left = [0.; 1024];
            let mut out_right = [0.; 1024];
            for n in 0..1024 {
                let i = (block * 1024 + n) as f64;
                left[n] = 0.2 * (0.11 * i).sin();
                right[n] = 0.13 * (0.07 * i).cos();
            }
            let specs: Vec<(u32, usize, f64)> = match block {
                0 => vec![(2, 1023, 0.7), (9, 1023, 0.8)],
                1 => vec![(20, 0, 1.), (0, 1023, 0.8), (4, 1023, 0.2)],
                2 => vec![(0, 1023, 0.6), (1, 1023, 0.65), (11, 512, 1.), (3, 0, 0.)],
                _ => vec![(10, 512, 1.), (5, 0, 1.)],
            };
            let points: Vec<[AutomationPoint; 1]> = specs
                .iter()
                .map(|&(_, offset, value)| [AutomationPoint { offset, value }])
                .collect();
            let lanes: Vec<AutomationLane<'_>> = specs
                .iter()
                .enumerate()
                .map(|(i, &(id, _, _))| AutomationLane {
                    id,
                    points: &points[i],
                })
                .collect();
            p.process_stereo_f64_automated(
                &left,
                &right,
                &mut out_left,
                &mut out_right,
                &lanes,
                None,
            )
            .unwrap();
            for n in 0..1024 {
                for (ch, y) in [out_left[n], out_right[n]].into_iter().enumerate() {
                    let offset = ((r * 4096 + block * 1024 + n) * 2 + ch) * 8;
                    let expected =
                        f64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
                    max = max.max((y - expected).abs());
                }
            }
        }
        println!("Full VST processor {fs}Hz max error {max:e}");
        assert!(max < 1e-12, "{fs}: {max}");
    }
}
