//! Extend handoff features without changing the original targets.
//! four_data [--all] <out.bin> <input1.bin> [<input2.bin> ...]
use magician_ai::insight::{equity::Table, four, value};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let table = Table::load(include_bytes!("../../../models/round4/round-equity.bin")).unwrap();
    let all = args[1] == "--all";
    let at = if all { 2 } else { 1 };
    let mut dst = BufWriter::new(File::create_new(&args[at]).unwrap());
    for path in &args[at + 1..] {
        let f = File::open(path).unwrap();
        let bytes = f.metadata().unwrap().len();
        assert_eq!(bytes % 256, 0);
        let mut src = BufReader::new(f);
        let mut records = 0;
        for _ in 0..bytes / 256 {
            let mut x = [0u8; value::INPUT];
            let mut y = [0u8; 32];
            src.read_exact(&mut x).unwrap();
            src.read_exact(&mut y).unwrap();
            let n = y[28] as usize;
            assert!((2..=5).contains(&n) && x[n - 2] == 255);
            let input = x.map(|v| v as f32 / 255.);
            if all {
                let features = four::expand_all(&input, n, &table);
                dst.write_all(&features.map(|v| (v * 255.).round() as u8))
                    .unwrap();
            } else if n == 4 {
                let features = four::expand(&input, &table);
                dst.write_all(&features.map(|v| (v * 255.).round() as u8))
                    .unwrap();
            } else {
                continue;
            }
            dst.write_all(&y).unwrap();
            records += 1;
        }
        eprintln!("{records} training examples from {path}");
    }
    dst.flush().unwrap();
}
