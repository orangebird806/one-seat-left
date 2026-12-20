//! Check a frozen Rust forward pass against held-out PyTorch probes.
//! check_export NETWORK.bin probes.json
use magician_ai::insight::{awareness, four, observer, population, reach, value};
use serde::Deserialize;
use std::fs;

#[derive(Deserialize)]
struct Probes {
    x: Vec<Vec<f32>>,
    y: Vec<Vec<f32>>,
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let raw = fs::read(&args[1]).unwrap();
    let probes: Probes = serde_json::from_slice(&fs::read(&args[2]).unwrap()).unwrap();
    assert!(!probes.x.is_empty() && probes.x.len() == probes.y.len());
    let mut error = 0f32;
    let mut scale = 0f32;
    for (x, y) in probes.x.iter().zip(&probes.y) {
        let output = match x.len() {
            reach::SPLIT if y.len() == reach::OUTPUTS => reach::Split::load(&raw)
                .unwrap()
                .logits(x.as_slice().try_into().unwrap())
                .to_vec(),
            reach::MIXED if y.len() == reach::OUTPUTS => reach::Mixed::load(&raw)
                .unwrap()
                .logits(x.as_slice().try_into().unwrap())
                .to_vec(),
            magician_ai::insight::calibration::DETAILED if y.len() == 24 => {
                use magician_ai::insight::calibration::{INPUT, Model};
                let recent = std::array::from_fn(|i| (x[INPUT + i] * 255.).round() as u8);
                Model::load(&raw)
                    .unwrap()
                    .temporal_logits(x[..INPUT].try_into().unwrap(), &recent)
                    .to_vec()
            }
            magician_ai::insight::calibration::LOCAL if y.len() == 3 => {
                magician_ai::insight::calibration::Single::load(&raw)
                    .unwrap()
                    .logits(x.as_slice().try_into().unwrap())
                    .to_vec()
            }
            population::ADAPTIVE if y.len() == 24 => population::Adaptive::load(&raw)
                .unwrap()
                .logits(x.as_slice().try_into().unwrap())
                .to_vec(),
            observer::INPUT
            | observer::WIDE
            | observer::RICH
            | observer::INFORMED
            | observer::SEQUENTIAL => observer::Observer::load(&raw).unwrap().predict(x),
            value::INPUT => value::Value::load(&raw)
                .unwrap()
                .logits(x.as_slice().try_into().unwrap())
                .to_vec(),
            four::INPUT => four::Four::load(&raw)
                .unwrap()
                .logits(x.as_slice().try_into().unwrap())
                .to_vec(),
            four::WIDE => four::All::load(&raw)
                .unwrap()
                .logits(x.as_slice().try_into().unwrap())
                .to_vec(),
            awareness::INPUT if y.len() == 13 => magician_ai::insight::response::Reply::load(&raw)
                .unwrap()
                .logits(x.as_slice().try_into().unwrap())
                .to_vec(),
            awareness::INPUT => awareness::Aware::load(&raw)
                .unwrap()
                .logits(x.as_slice().try_into().unwrap())
                .to_vec(),
            magician_ai::insight::feint::INPUT if y.len() == 8 => {
                magician_ai::insight::feint::Model::load(&raw)
                    .unwrap()
                    .logits(x.as_slice().try_into().unwrap())
                    .to_vec()
            }
            magician_ai::insight::calibration::INPUT if y.len() == 24 => {
                magician_ai::insight::calibration::Model::load(&raw)
                    .unwrap()
                    .logits(x.as_slice().try_into().unwrap())
                    .to_vec()
            }
            awareness::WIDE => awareness::Multi::load(&raw)
                .unwrap()
                .logits(x.as_slice().try_into().unwrap())
                .to_vec(),
            population::INPUT if y.len() == 24 => magician_ai::insight::reach::Model::load(&raw)
                .unwrap()
                .logits(x.as_slice().try_into().unwrap())
                .to_vec(),
            population::INPUT => population::Model::load(&raw)
                .unwrap()
                .logits(x.as_slice().try_into().unwrap())
                .to_vec(),
            n => panic!("unexpected input dimension {n}"),
        };
        assert_eq!(output.len(), y.len());
        for (&expected, actual) in y.iter().zip(output) {
            assert!(actual.is_finite() && expected.is_finite());
            error = error.max((actual - expected).abs());
            scale = scale.max(expected.abs());
        }
    }
    println!(
        "{} probes, max logit error {error}, peak {scale}",
        probes.x.len()
    );
    assert!(error < 0.0003 + 0.00001 * scale);
}
