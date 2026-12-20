//! Erase what a tap selects: `erase_file in.png x y out.png` (x, y in the picture's pixels); also writes the mask.
fn main() -> Result<(), sergi_ai::Error> {
    let a: Vec<String> = std::env::args().collect();
    let m = sergi_ai::Models::at("models".into());
    let img = image::open(&a[1])?.to_rgba8();
    let (x, y): (f32, f32) = (a[2].parse()?, a[3].parse()?);
    let mask = sergi_ai::select::Segmenter::new(&m, &img)?.mask(&[sergi_ai::Point { x, y, positive: true }])?;
    mask.save(format!("{}.mask.png", a[4]))?;
    let t = std::time::Instant::now();
    let out = sergi_ai::erase::erase(&m, &img, &mask)?;
    println!("erase {:.2?}", t.elapsed());
    out.save(&a[4])?;
    Ok(())
}
