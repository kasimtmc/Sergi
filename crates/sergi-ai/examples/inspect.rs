//! Prints a model's inputs and outputs: `cargo run -p sergi-ai --example inspect -- models/x.onnx`.

fn main() -> Result<(), sergi_ai::Error> {
    for path in std::env::args().skip(1) {
        let session = sergi_ai::ort::session::Session::builder(sergi_ai::environment()?)?.commit_from_file(&path)?;
        println!("== {path}");
        for i in session.inputs() {
            println!("  in  {} {:?}", i.name(), i.dtype());
        }
        for o in session.outputs() {
            println!("  out {} {:?}", o.name(), o.dtype());
        }
    }
    Ok(())
}
