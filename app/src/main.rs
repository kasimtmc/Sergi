use kompoz::prelude::*;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cwd = std::env::current_dir().unwrap_or_default();
    if let Some(request) = sergi::platform::open_request_of(&args, &cwd) {
        sergi::platform::open_requested(request);
    }
    App::new(sergi::TITLE).id(kompoz::app_id!()).single_instance(true).application(window)
}

/// Sergi's window: the Yurt design line's window, frosted glass (a transparent window, the system blurring what is behind
/// it) under the desktop's own title bar, or in Yurt under KompozR's own frame (`own_frame`); closing it ends Sergi.
fn window(app: &ApplicationScope) {
    let app = app.clone();
    kompozable_block!({
        let exit = app.clone();
        Window(
            on_close_request = move || exit.exit_application(),
            state = remember_window_state(size = DpSize(1280.dp(), 800.dp())),
            title = sergi::TITLE.to_string(),
            transparent = true,
            backdrop = WindowBackdrop::Blur,
            own_frame = true,
            content = |_: &FrameWindowScope| sergi::App(),
        );
    });
}
