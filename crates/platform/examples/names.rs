//! Times our own list of files: `names <a word> …`. With BARDECK_HOME set it leaves the real one alone.
use bardeck_platform::names;
use std::time::Instant;
fn main() {
    println!("made or read: {}", names::measure());
    println!("once more:    {}", names::measure());
    for q in std::env::args().skip(1) {
        let mut took = vec![];
        let mut hits = vec![];
        for _ in 0..5 {
            let t = Instant::now();
            hits = names::search(&q, 8, || true).unwrap_or_default();
            took.push(t.elapsed().as_micros() as f32 / 1000.0);
        }
        took.sort_by(f32::total_cmp);
        println!("{q}: {:.1} ms (worst {:.1}), {} found", took[2], took[4], hits.len());
        for h in hits.iter().take(4) {
            println!("    {}", h.path);
        }
    }
}
