//! `enhance_file in out`: the enhancement on a file, timed.
fn main() -> Result<(), sergi_ai::Error> {
    let a: Vec<String> = std::env::args().collect();
    let m = sergi_ai::Models::at("models".into());
    let img = image::open(&a[1])?.to_rgba8();
    let t = std::time::Instant::now();
    sergi_ai::enhance::enhance(&m, &img)?.save(&a[2])?;
    println!("enhance {:?} -> {:.2?}", img.dimensions(), t.elapsed());
    Ok(())
}
