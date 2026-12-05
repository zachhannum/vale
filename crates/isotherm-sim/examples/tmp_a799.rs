use std::time::Instant;
fn main() {
    let flat = isotherm_world::World::flat("Measure", isotherm_world::Planet::earth(), 8);
    for steps in [2u64, 4, 8] {
        let mut m = isotherm_sim::Model::new(&flat, 32);
        m.run(1);
        let t = Instant::now(); m.run(steps);
        println!("flat measure {steps} steps: {:.2} ms/step", t.elapsed().as_secs_f64()*1000.0/steps as f64);
    }
    for (name, w) in [("flat", flat.copy()), ("earth", isotherm_import::earth().unwrap())] {
        let mut m = isotherm_sim::Model::new(&w, 32);
        let t = Instant::now(); m.run(360);
        let y1 = t.elapsed().as_secs_f64();
        let t = Instant::now(); m.run(360);
        println!("{name}: year 1 {y1:.1} s, year 2 {:.1} s", t.elapsed().as_secs_f64());
    }
}
