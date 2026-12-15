//! The viewer's details: when, the file, its size, the album, and the photo's EXIF (camera, exposure, location as
//! coordinates: no map, which would need the network).

use crate::Res;
use gallery_index::{ExifInfo, MediaItem, MediaKind, read_exif, read_exif_bytes};
use kompoz::prelude::*;
use std::rc::Rc;

fn human_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1.0 { format!("{mb:.1} MB") } else { format!("{} KB", bytes / 1024) }
}

#[kompozable]
pub fn InfoSheet(item: MediaItem, on_dismiss: Rc<dyn Fn()>) {
    let exif = remember_keyed(item.id, || mutable_state_of(None::<ExifInfo>));
    let of = item.clone();
    LaunchedEffect(item.id, async {
        let of = of.clone();
        let read = with_context_background(Dispatchers::IO, move || async move {
            match crate::safe::is_sealed(&of) {
                true if of.kind == MediaKind::Image => read_exif_bytes(&crate::safe::content(&of)?),
                true => None,
                false => read_exif(std::path::Path::new(&of.path)),
            }
        })
        .await;
        exif.set(read);
    });
    let when = chrono::DateTime::from_timestamp_millis(item.sort_time_ms())
        .unwrap_or_default()
        .with_timezone(&chrono::Local)
        .format("%Y-%m-%d %H:%M")
        .to_string();
    let name = item.path.rsplit('/').next().unwrap_or_default().to_string();
    let (w, h) = (item.width as i32, item.height as i32);
    let file_line = if w > 0 {
        format!("{}  ·  {}  ·  {}", name, human_size(item.size), string_resource_formatted(Res::string::info_resolution(), &[&w, &h]))
    } else {
        format!("{}  ·  {}", name, human_size(item.size))
    };
    let album = item.bucket_name.clone();
    crate::ui::glass::GlassSheet(
        on_dismiss,
        content = move || {
            Column(
                modifier = Modifier.fill_max_width().padding_sides(start = 24.dp(), end = 24.dp(), bottom = 32.dp()),
                vertical_arrangement = Arrangement::spaced_by(16.dp()),
                content = || {
                    Text(when.clone(), style = MaterialTheme::typography().title_medium);
                    InfoRow(string_resource(Res::string::info_file()), file_line.clone());
                    InfoRow(string_resource(Res::string::info_album()), album.clone());
                    if let Some(e) = exif.get() {
                        let mut camera = vec![];
                        camera.extend(e.camera.clone());
                        camera.extend(e.lens.clone());
                        let mut shot = vec![];
                        shot.extend(e.f_number.map(|f| format!("ƒ/{f}")));
                        shot.extend(e.exposure.clone().map(|x| format!("{x} s")));
                        shot.extend(e.iso.map(|i| format!("ISO {i}")));
                        shot.extend(e.focal_mm.map(|f| format!("{f} mm")));
                        if !camera.is_empty() || !shot.is_empty() {
                            InfoRow(string_resource(Res::string::info_camera()), format!("{}\n{}", camera.join("  ·  "), shot.join("  ·  ")).trim().to_string());
                        }
                        if let Some((lat, lon)) = e.gps {
                            InfoRow(string_resource(Res::string::info_location()), format!("{lat:.5}, {lon:.5}"));
                        }
                    }
                },
            );
        },
    );
}

#[kompozable]
fn InfoRow(label: String, value: String) {
    Column(content = move || {
        Text(label.clone(), style = MaterialTheme::typography().label_medium, color = MaterialTheme::color_scheme().on_surface_variant);
        Text(value.clone(), style = MaterialTheme::typography().body_medium);
    });
}
