//! Runs the second set of tools on a picture: `tools2 in.png out_dir` (enhance, colorize, the five styles, sketch).
use sergi_ai::{Models, Style, colorize, enhance, style};
use std::time::Instant;
fn main() -> Result<(), sergi_ai::Error> {
    let a: Vec<String> = std::env::args().collect();
    let m = Models::at("models".into());
    let img = image::open(&a[1])?.to_rgba8();
    let out = std::path::Path::new(&a[2]);
    let t = Instant::now();
    enhance::enhance(&m, &img)?.save(out.join("enhance.png"))?;
    println!("enhance {:.2?}", t.elapsed());
    let t = Instant::now();
    colorize::colorize(&m, &image::DynamicImage::ImageRgba8(img.clone()).grayscale().to_rgba8())?.save(out.join("colorize.png"))?;
    println!("colorize {:.2?}", t.elapsed());
    for s in Style::ALL {
        let t = Instant::now();
        style::stylize(&m, &img, s)?.save(out.join(format!("{s:?}.png")))?;
        println!("{s:?} {:.2?}", t.elapsed());
    }
    let t = Instant::now();
    style::sketch(&m, &img)?.save(out.join("sketch.png"))?;
    println!("sketch {:.2?}", t.elapsed());
    Ok(())
}
