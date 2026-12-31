//! Photos another app opened in Sergi that aren't in the library (a file shared from elsewhere, the desktop's "Open
//! with"): shown on their own, zoomable, with only Share; several paged through (a swipe, the arrow keys). A tap
//! hides and shows the bar over the photo, as in the library's viewer.

use crate::Res;
use crate::platform::bridge;
use kompoz::prelude::*;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

#[kompozable]
pub fn SingleViewer(paths: Arc<[PathBuf]>, failed: bool, on_close: Rc<dyn Fn()>) {
    let opened = Arc::as_ptr(&paths) as *const u8 as usize;
    let count = paths.len() as i32;
    let pager = remember_pager_state(initial_page = 0, page_count = move || count);
    LaunchedEffect(opened, async {
        if pager.current_page() != 0 {
            pager.request_scroll_to_page(0);
        }
    });
    let page = (pager.current_page().max(0) as usize).min(paths.len().saturating_sub(1));
    let path = paths.get(page).cloned().unwrap_or_default();
    let shown_path = path.clone();
    DisposableEffect(path.clone(), || {
        crate::platform::set_shown(&[crate::platform::Shown::File { path: shown_path.clone(), mime: "image/*".into() }]);
        on_dispose(|| crate::platform::set_shown(&[]))
    });
    let focus = remember(FocusRequester::new);
    let fr = focus.clone();
    LaunchedEffect((), async move {
        fr.request_focus();
    });
    let keys = {
        let pager = pager.clone();
        move |e: &KeyEvent| -> bool {
            if e.r#type != KeyEventType::KeyDown {
                return false;
            }
            let to = match e.key {
                Key::DirectionLeft => pager.current_page() - 1,
                Key::DirectionRight => pager.current_page() + 1,
                _ => return false,
            };
            if (0..count).contains(&to) {
                pager.request_scroll_to_page(to);
            }
            true
        }
    };
    let bar = remember(|| mutable_state_of(true));
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    // (the viewer's ground by the theme: a file outside the library has no thumbnail to take colours from, so ours)
    let colors = MaterialTheme::color_scheme();
    let (ground, ink, dark) = (colors.background, colors.on_surface, colors.background.luminance() < 0.5);
    Box(
        modifier = Modifier.fill_max_size().background(crate::ui::glass::screen_ground_here(ground)).focus_requester(&focus).on_key_event(keys).focusable(),
        content = move || {
            crate::ui::shell::OwnGround(dark);
            // (none yet: still being copied from the app that opened it, or it couldn't be read)
            if paths.is_empty() {
                Box(modifier = Modifier.fill_max_size(), content_alignment = Alignment::Center, content = move || {
                    if failed {
                        Text(string_resource(Res::string::couldnt_open()), color = ink);
                    } else {
                        IndeterminateCircularProgressIndicator();
                    }
                });
            }
            let paths = paths.clone();
            HorizontalPager(
                pager.clone(),
                modifier = Modifier.fill_max_size(),
                page_spacing = 8.dp(),
                page_content = move |p: i32| {
                    let path = paths[p as usize].clone();
                    let bar = bar.clone();
                    key(&path.clone(), move || {
                        let zoom = remember_zoomable_state(zoom_spec = ZoomSpec(max_zoom_factor = 8.0));
                        AsyncImage(
                            crate::ui::viewer::photo_request(path.to_string_lossy().to_string().into()),
                            None,
                            modifier = Modifier
                                .fill_max_size()
                                .zoomable(zoom, on_click = Some(Rc::new(move |_| bar.set(!bar.get())) as Rc<dyn Fn(Offset)>)),
                            content_scale = ContentScale::Inside,
                        );
                    });
                },
            );
            // (a tap took the bar off the photo; while none is shown it stays, the way back)
            if !bar.get() && count > 0 {
                return;
            }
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
                            crate::ui::tip::TipIcon(
                                crate::ui::icons::ArrowBack(),
                                Some(string_resource(Res::string::back())),
                                tint = ink,
                            )
                        },
                    );
                    Text(name.clone(), color = ink, max_lines = 1, modifier = Modifier.weight(1.0));
                    // (nothing to share while the photo comes, or when it couldn't be read)
                    if count > 0 && bridge().has(crate::platform::Feature::Share) {
                        IconButton(
                            on_click = || bridge().share_opened(),
                            content = || {
                                crate::ui::tip::TipIcon(crate::ui::icons::Share(), Some(string_resource(Res::string::share())), tint = ink)
                            },
                        );
                    }
                },
            );
        },
    );
}
