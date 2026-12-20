//! The viewer's "read text": the photo's text read (gallery-ai's PP-OCRv5) from the photo itself, shown to select from
//! and copied whole. Its models are asked for here the first time.

use crate::Res;
use gallery_ai::Feature;
use gallery_index::MediaItem;
use kompoz::prelude::*;
use std::rc::Rc;

#[kompozable]
pub fn TextSheet(item: MediaItem, on_close: Rc<dyn Fn()>) {
    let downloads = crate::downloads::downloads();
    let ready = crate::texts::available();
    // the text read: none while reading
    let result = remember_keyed(item.id, || mutable_state_of(None::<Result<String, String>>));
    let (r, it) = (result.clone(), item.clone());
    LaunchedEffect((item.id, ready), async move {
        if !ready {
            return;
        }
        let it = it.clone();
        let read = with_context_background(Dispatchers::Default, move || async move { crate::texts::read_now(&it) }).await;
        r.set(Some(read));
    });
    let clipboard = LocalClipboardManager.current();
    let got = result.get();
    let text = got.clone().and_then(|r| r.ok()).filter(|t| !t.trim().is_empty());
    let (c1, c2) = (on_close.clone(), on_close.clone());
    AlertDialog(
        on_dismiss_request = move || c1(),
        modifier = crate::ui::glass::dialog(),
        container_color = Color::Transparent,
        tonal_elevation = 0.dp(),
        title = Some(Rc::new(|| Text(string_resource(Res::string::text_read())))),
        text = Some(Rc::new(move || {
            if !ready {
                let job = downloads.jobs.get(&Feature::Text).cloned();
                Column(
                    vertical_arrangement = Arrangement::spaced_by(12.dp()),
                    content = move || {
                        let size = format!("{} MB", (Feature::Text.size() as f64 / 1_000_000.0).round() as u64);
                        Text(string_resource_formatted(Res::string::text_needs_models(), &[&size]));
                        match job.clone() {
                            Some(crate::downloads::Download::Running { done, total }) => {
                                let share = if total == 0 { 0.0 } else { done as f32 / total as f32 };
                                LinearProgressIndicator(move || share, modifier = Modifier.fill_max_width());
                            }
                            failed => {
                                if failed.is_some() {
                                    Text(string_resource(Res::string::download_failed()), color = MaterialTheme::color_scheme().error);
                                }
                                FilledTonalButton(
                                    on_click = || crate::downloads::start(Feature::Text),
                                    content = move || Text(string_resource_formatted(Res::string::download_size(), &[&size])),
                                );
                            }
                        }
                    },
                );
                return;
            }
            match got.clone() {
                None => {
                    Row(
                        vertical_alignment = Alignment::CenterVertically,
                        horizontal_arrangement = Arrangement::spaced_by(12.dp()),
                        content = || {
                            IndeterminateCircularProgressIndicator(modifier = Modifier.size(20.dp()));
                            Text(string_resource(Res::string::text_reading()));
                        },
                    );
                }
                Some(Err(e)) => Text(string_resource_formatted(Res::string::ai_failed(), &[&e]), color = MaterialTheme::color_scheme().error),
                Some(Ok(t)) if t.trim().is_empty() => Text(string_resource(Res::string::text_none())),
                Some(Ok(t)) => {
                    Box(
                        modifier = Modifier.height_in(max = 360.dp()).vertical_scroll(&remember_scroll_state()),
                        content = move || {
                            let t = t.clone();
                            SelectionContainer(content = move || Text(t.clone()));
                        },
                    );
                }
            }
        })),
        confirm_button = move || {
            if let Some(t) = text.clone() {
                let (clip, close) = (clipboard.clone(), c2.clone());
                TextButton(
                    on_click = move || {
                        clip.set_text(AnnotatedString::from(t.clone()));
                        close();
                    },
                    content = || Text(string_resource(Res::string::text_copy())),
                );
            } else {
                let close = c2.clone();
                TextButton(on_click = move || close(), content = || Text(string_resource(Res::string::done())));
            }
        },
    );
}
