//! `search img1 img2 … -- text1 text2 …`: each text's similarity to each picture, and the timings.
use sergi_ai::{Models, search};
fn main() -> Result<(), sergi_ai::Error> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let split = a.iter().position(|x| x == "--").unwrap_or(a.len());
    let m = Models::at("models".into());
    let mut images = Vec::new();
    for p in &a[..split] {
        let img = image::open(p)?.to_rgba8();
        let t = std::time::Instant::now();
        let v = search::embed_image(&m, &img)?;
        println!("image {} in {:.2?}", p.rsplit('/').next().unwrap(), t.elapsed());
        images.push((p.rsplit('/').next().unwrap().to_string(), v));
    }
    let q = search::Query::new(&m)?;
    for text in &a[split + 1..] {
        let t = std::time::Instant::now();
        let v = q.embed(&m, text)?;
        let row: Vec<String> = images.iter().map(|(n, iv)| format!("{n}={:.3}", search::similarity(&v, iv))).collect();
        println!("{text:>24} ({:.0?}): {}", t.elapsed(), row.join("  "));
    }
    Ok(())
}
