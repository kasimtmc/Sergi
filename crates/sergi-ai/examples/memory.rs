//! One tool on a 4000×3000 picture (arg: matte | select | erase); the process's peak memory (VmHWM).
use image::{GrayImage, Luma, Rgba, RgbaImage};
fn peak() -> String {
    std::fs::read_to_string("/proc/self/status").unwrap_or_default().lines()
        .filter(|l| l.starts_with("VmHWM")).map(|l| l.split_whitespace().take(2).collect::<Vec<_>>().join(" ")).collect()
}
fn main() -> Result<(), sergi_ai::Error> {
    let m = sergi_ai::Models::at("models".into());
    let img = RgbaImage::from_fn(4000, 3000, |x, y| Rgba([(x % 256) as u8, (y % 256) as u8, 120, 255]));
    let mut mask = GrayImage::new(4000, 3000);
    for y in 1400..1700 { for x in 1800..2200 { mask.put_pixel(x, y, Luma([255])); } }
    match std::env::args().nth(1).as_deref() {
        Some("matte") => { sergi_ai::background::matte(&m, &img)?; }
        Some("select") => { let s = sergi_ai::select::Segmenter::new(&m, &img)?; s.mask(&[sergi_ai::Point { x: 2000.0, y: 1500.0, positive: true }])?; }
        _ => { sergi_ai::erase::erase(&m, &img, &mask)?; }
    }
    println!("{:?} {}", std::env::args().nth(1), peak());
    Ok(())
}
