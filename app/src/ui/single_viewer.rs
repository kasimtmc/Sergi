//! A photo another app opened in Gallery that isn't in the library (a file shared from elsewhere): shown alone,
//! zoomable, with only Share.

use crate::Res;
use crate::platform::bridge;
use kompoz::prelude::*;
use std::path::PathBuf;
use std::rc::Rc;

#[kompozable]
pub fn SingleViewer(path: PathBuf, on_close: Rc<dyn Fn()>) {
    let zoom = remember_zoomable_state(zoom_spec = ZoomSpec(max_zoom_factor = 8.0));
    let shown_path = path.clone();
    DisposableEffect(path.clone(), || {
        crate::platform::set_shown(&[crate::platform::Shown::File { path: shown_path.clone(), mime: "image/*".into() }]);
        on_dispose(|| crate::platform::set_shown(&[]))
    });
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    // (the viewer's ground by the theme: a file outside the library has no thumbnail to take colours from, so ours)
    let colors = MaterialTheme::color_scheme();
    let (ground, ink, dark) = (colors.background, colors.on_surface, colors.background.luminance() < 0.5);
    Box(
        modifier = Modifier.fill_max_size().background(ground),
        content = move || {
            crate::ui::shell::OwnGround(dark);
            AsyncImage(
                crate::ui::viewer::photo_request(path.to_string_lossy().to_string().into()),
                None,
                modifier = Modifier.fill_max_size().zoomable(zoom.clone()),
                content_scale = ContentScale::Inside,
            );
            let close = on_close.clone();
            Row(
                modifier = Modifier
                    .fill_max_width()
                    .then(crate::ui::glass::bar())
                    .window_insets_padding(WindowInsets::status_bars())
                    .padding_hv(4.dp(), 4.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    let close = close.clone();
                    IconButton(
                        on_click = move || close(),
                        content = || {
                            VectorIcon(
                                Icons::AutoMirrored::Filled::ArrowBack(),
                                Some(string_resource(Res::string::back())),
                                tint = ink,
                            )
                        },
                    );
                    Text(name.clone(), color = ink, max_lines = 1, modifier = Modifier.weight(1.0));
                    if bridge().has(crate::platform::Feature::Share) {
                        IconButton(
                            on_click = || bridge().share_opened(),
                            content = || {
                                VectorIcon(Icons::Filled::Share(), Some(string_resource(Res::string::share())), tint = ink)
                            },
                        );
                    }
                },
            );
        },
    );
}
