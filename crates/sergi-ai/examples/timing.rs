//! Each tool twice (the first loads its model): how long a run takes once loaded.
use image::{GrayImage, Luma, Rgba, RgbaImage};
use std::time::Instant;
fn main() -> Result<(), sergi_ai::Error> {
    let m = sergi_ai::Models::at("models".into());
    let img = RgbaImage::from_fn(1600, 1200, |x, y| Rgba([(x % 256) as u8, (y % 256) as u8, 120, 255]));
    let mut mask = GrayImage::new(1600, 1200);
    for y in 500..600 { for x in 700..820 { mask.put_pixel(x, y, Luma([255])); } }
    for round in 0..2 {
        let t = Instant::now(); sergi_ai::background::matte(&m, &img)?; let a = t.elapsed();
        let t = Instant::now(); let s = sergi_ai::select::Segmenter::new(&m, &img)?; let b = t.elapsed();
        let t = Instant::now(); s.mask(&[sergi_ai::Point { x: 760.0, y: 550.0, positive: true }])?; let c = t.elapsed();
        let t = Instant::now(); sergi_ai::erase::erase(&m, &img, &mask)?; let d = t.elapsed();
        println!("round {round}: matte {a:.2?}  select encode {b:.2?}  tap {c:.2?}  erase {d:.2?}");
    }
    Ok(())
}
