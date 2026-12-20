//! `faces in out`: the faces found (printed) and restored, timed.
fn main() -> Result<(), sergi_ai::Error> {
    let a: Vec<String> = std::env::args().collect();
    let m = sergi_ai::Models::at("models".into());
    let img = image::open(&a[1])?.to_rgba8();
    let t = std::time::Instant::now();
    let faces = sergi_ai::face::detect(&m, &img)?;
    println!("{} faces in {:.2?}", faces.len(), t.elapsed());
    for f in &faces {
        println!("  {:?} {:.2}", f.rect.map(|v| v.round()), f.score);
    }
    let t = std::time::Instant::now();
    sergi_ai::face::restore_faces(&m, &img)?.save(&a[2])?;
    println!("restored in {:.2?}", t.elapsed());
    Ok(())
}
