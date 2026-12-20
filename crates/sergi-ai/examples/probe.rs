//! Runs a model once on zeros: `probe model.onnx input_name c h w` (checks a size the model says it doesn't take).
use sergi_ai::ort::{session::Session, value::Tensor};
fn main() -> Result<(), sergi_ai::Error> {
    let a: Vec<String> = std::env::args().collect();
    let (c, h, w): (usize, usize, usize) = (a[3].parse()?, a[4].parse()?, a[5].parse()?);
    let mut s = Session::builder(sergi_ai::environment()?)?.commit_from_file(&a[1])?;
    let t = std::time::Instant::now();
    let out = s.run(sergi_ai::ort::inputs![a[2].as_str() => Tensor::from_array(([1usize, c, h, w], vec![0.5f32; c * h * w]))?])?;
    for (name, v) in out.iter() {
        let (shape, _) = v.try_extract_tensor::<f32>()?;
        println!("{name}: {shape:?} in {:.2?}", t.elapsed());
    }
    Ok(())
}
