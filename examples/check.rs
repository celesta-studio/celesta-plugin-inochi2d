//! Checks that frames depend only on their time and data: frames asked in
//! order, out of order, and from a fresh provider must match bit for bit.
//! Prints a hash of every frame, so two runs (two processes) can be compared.
//!
//!   cargo run --release -p celesta-plugin-inochi2d --example check -- <puppet>

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::time::Instant;

use celesta_plugin::{ContentFrame, ContentProvider, ModelId};
use celesta_plugin_inochi2d::{InochiProvider, PLUGIN};
use serde_json::json;

fn hash(frame: &ContentFrame) -> u64 {
    let ContentFrame::Meshes(frame) = frame else {
        panic!("not meshes")
    };
    let mut h = DefaultHasher::new();
    for mesh in &frame.meshes {
        mesh.index.hash(&mut h);
        mesh.visible.hash(&mut h);
        mesh.opacity.to_bits().hash(&mut h);
        for p in &mesh.positions {
            p[0].to_bits().hash(&mut h);
            p[1].to_bits().hash(&mut h);
        }
    }
    h.finish()
}

fn open(path: &str) -> (InochiProvider, ModelId) {
    let mut provider = InochiProvider::default();
    let assets = BTreeMap::from([("model".to_string(), PathBuf::from(path))]);
    let opened = provider.open(PLUGIN, &assets).unwrap();
    if let celesta_plugin::ContentModel::Meshes(model) = &opened.content {
        let masked = model.meshes.iter().filter(|m| m.mask.is_some()).count();
        eprintln!(
            "meshes: {}, masked: {masked}, groups: {}",
            model.meshes.len(),
            model.groups.len()
        );
    }
    for notice in &opened.notices {
        eprintln!("notice: {:?} {}", notice.level, notice.message);
    }
    (provider, opened.model)
}

fn main() {
    let path = std::env::args().nth(1).expect("a puppet path");
    let data = json!({ "tracks": {
        "Head:: Yaw-Pitch": [
            { "time": 0.0, "value": [0.0, 0.0] },
            { "time": 0.5, "value": [1.0, 0.0] },
            { "time": 1.0, "value": [-1.0, 0.0] },
            { "time": 1.5, "value": [0.0, 0.0] }
        ]
    }});
    let times: Vec<f64> = (0..60).map(|f| f as f64 / 30.0).collect();

    let (mut a, model_a) = open(&path);
    let start = Instant::now();
    let in_order: Vec<u64> = times
        .iter()
        .map(|t| hash(&a.frame(model_a, *t, &data, None).unwrap()))
        .collect();
    eprintln!("60 frames in order: {:?}", start.elapsed());

    let (mut b, model_b) = open(&path);
    let mut shuffled: Vec<usize> = (0..times.len()).collect();
    // A fixed scramble: every 7th index around the ring.
    shuffled.sort_by_key(|i| (i * 7) % times.len());
    let start = Instant::now();
    let mut out_of_order = vec![0; times.len()];
    for i in shuffled {
        out_of_order[i] = hash(&b.frame(model_b, times[i], &data, None).unwrap());
    }
    eprintln!("60 frames out of order: {:?}", start.elapsed());

    let mismatches = in_order
        .iter()
        .zip(&out_of_order)
        .filter(|(x, y)| x != y)
        .count();
    eprintln!(
        "in order vs out of order: {mismatches} of {} frames differ",
        times.len()
    );

    // The head is still at the end, but the hair keeps swinging after it.
    let still = hash(&a.frame(model_a, 1.6, &data, None).unwrap());
    let later = hash(&a.frame(model_a, 1.9, &data, None).unwrap());
    eprintln!(
        "physics after the head stops: {}",
        if still != later { "moves" } else { "still" }
    );

    let mut all = DefaultHasher::new();
    in_order.hash(&mut all);
    println!("frames hash: {:016x}", all.finish());
}
