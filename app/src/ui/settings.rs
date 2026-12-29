//! The settings screen: the look (theme, the system's colours), the AI models, a page each for the grid, the editor,
//! the videos and Konrul, the hidden albums (`hidden.rs`), and about the app (its version, the licences of what it carries).

use crate::Res;
use crate::platform::bridge;
use crate::settings::{self, QUALITIES, SEEK_STEPS, SUBTITLE_SIZES, Language, SaveAs, Theme};
use sergi_index::konrul::KonrulStatus;
use sergi_index::COLUMN_STEPS;
use kompoz::prelude::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Main,
    Grid,
    Editor,
    Videos,
    Konrul,
}

#[kompozable]
pub fn SettingsScreen(on_back: Rc<dyn Fn()>) {
    let page = remember(|| mutable_state_of(Page::Main));
    let to_main = page.clone();
    BackHandler(enabled = page.get() != Page::Main, on_back = move || to_main.set(Page::Main));
    let now = page.get();
    let title = match now {
        Page::Main => Res::string::settings(),
        Page::Grid => Res::string::settings_grid(),
        Page::Editor => Res::string::settings_editor(),
        Page::Videos => Res::string::settings_videos(),
        Page::Konrul => Res::string::settings_konrul(),
    };
    let up = page.clone();
    // (over the home screen as a pane of glass: what is under it blurred and veiled, taps and keys kept from it)
    let focus = remember(FocusRequester::new);
    let f = focus.clone();
    LaunchedEffect((), async move {
        if !cfg!(target_os = "android") {
            f.request_focus();
        }
    });
    Box(
        modifier = crate::ui::glass::screen()
            .fill_max_size()
            .pointer_input((), |s: kompoz::ui::input::PointerInputScope| async move { s.detect_tap_gestures().await })
            .focus_requester(&focus)
            .focusable(),
        content = move || {
    let (on_back, up, page, title) = (on_back.clone(), up.clone(), page.clone(), title);
    Scaffold(
        container_color = Color::Transparent,
        top_bar = move || {
            let (back, up, title) = (on_back.clone(), up.clone(), title.clone());
            TopAppBar(
                colors = TopAppBarDefaults.top_app_bar_colors(container_color = Color::Transparent, scrolled_container_color = Color::Transparent),
                title = move || Text(string_resource(title.clone())),
                navigation_icon = move || {
                    let (back, up) = (back.clone(), up.clone());
                    IconButton(
                        on_click = move || if up.get() == Page::Main { back() } else { up.set(Page::Main) },
                        content = || crate::ui::tip::TipIcon(crate::ui::icons::ArrowBack(), Some(string_resource(Res::string::back()))),
                    );
                },
            );
        },
        content = move |padding: PaddingValues| {
            let page = page.clone();
            // (each page its own scroll)
            key(&format!("{now:?}"), || {
                Column(
                    modifier = Modifier
                        .padding_values(padding)
                        .fill_max_size()
                        .vertical_scroll(&remember_scroll_state())
                        .window_insets_padding(WindowInsets::navigation_bars()),
                    content = move || {
                        match now {
                            Page::Main => MainPage(page.clone()),
                            Page::Grid => GridPage(),
                            Page::Editor => EditorPage(),
                            Page::Videos => VideosPage(),
                            Page::Konrul => KonrulPage(),
                        }
                        Spacer(modifier = Modifier.height(24.dp()));
                    },
                );
            });
        },
    );
        },
    );
}

#[kompozable]
fn MainPage(page: MutableState<Page>) {
    let s = settings::get();
    Heading(string_resource(Res::string::settings_look()));
    Choice(
        string_resource(Res::string::settings_theme()),
        None,
        vec![
            (string_resource(Res::string::settings_theme_auto()), s.theme == Theme::Auto),
            (string_resource(Res::string::settings_theme_light()), s.theme == Theme::Light),
            (string_resource(Res::string::settings_theme_dark()), s.theme == Theme::Dark),
        ],
        Rc::new(|i| settings::change(|s| s.theme = [Theme::Auto, Theme::Light, Theme::Dark][i])),
    );
    // (each language named in itself, as a person who can't read the other finds theirs)
    Choice(
        string_resource(Res::string::settings_language()),
        None,
        vec![
            (string_resource(Res::string::settings_language_system()), s.language == Language::System),
            ("Türkçe".to_string(), s.language == Language::Turkish),
            ("English".to_string(), s.language == Language::English),
        ],
        Rc::new(|i| settings::change(|s| s.language = [Language::System, Language::Turkish, Language::English][i])),
    );
    Toggle(
        string_resource(Res::string::settings_system_colors()),
        string_resource(Res::string::settings_system_colors_info()),
        s.system_colors,
        Rc::new(|v| settings::change(|s| s.system_colors = v)),
    );
    // (a desktop window has its glass under the screens, no picture's colours to choose)
    if crate::ui::glass::pictures_here() {
        Toggle(
            string_resource(Res::string::settings_photo_ground()),
            string_resource(Res::string::settings_photo_ground_info()),
            s.photo_ground,
            Rc::new(|v| settings::change(|s| s.photo_ground = v)),
        );
    }
    if crate::platform::bridge().has(crate::platform::Feature::RecentsBlur) {
        Toggle(
            string_resource(Res::string::settings_blur_recents()),
            string_resource(Res::string::settings_blur_recents_info()),
            s.blur_recents,
            Rc::new(|v| settings::change(|s| s.blur_recents = v)),
        );
    }
    LibraryRows();
    Heading(string_resource(Res::string::settings_features()));
    for (to, title, info) in [
        (Page::Grid, Res::string::settings_grid(), Res::string::settings_grid_info()),
        (Page::Editor, Res::string::settings_editor(), Res::string::settings_editor_info()),
        (Page::Videos, Res::string::settings_videos(), Res::string::settings_videos_info()),
        (Page::Konrul, Res::string::settings_konrul(), Res::string::settings_konrul_info()),
    ] {
        if to == Page::Konrul && !crate::platform::bridge().has(crate::platform::Feature::Konrul) {
            continue;
        }
        let page = page.clone();
        Item(string_resource(title), string_resource(info), Some(Rc::new(move || page.set(to))));
    }
    Item(
        string_resource(Res::string::settings_hidden()),
        string_resource(if bridge().has(crate::platform::Feature::Encryption) { Res::string::settings_hidden_row() } else { Res::string::settings_hidden_row_desktop() }),
        Some(Rc::new(crate::vault::enter_settings)),
    );
    Heading(string_resource(Res::string::settings_ai()));
    Item(
        string_resource(Res::string::models_open()),
        string_resource(Res::string::settings_models_info()),
        Some(Rc::new(crate::ui::models::open)),
    );
    Heading(string_resource(Res::string::settings_about()));
    UpdatesCard();
    Item(string_resource(Res::string::settings_licences()), string_resource(Res::string::settings_licences_info()), None);
}

/// Sergi's version and its updates, as Konrul has them: what the update is doing, Check (Update when a newer one is
/// out), the release's notes, and the switch for the checks by themselves.
#[kompozable]
fn UpdatesCard() {
    use crate::updates::{self, Failure, Kind, Status};
    let status = updates::status();
    let kind = remember(updates::kind);
    let mb = |b: u64| format!("{:.1} MB", b as f64 / 1_048_576.0);
    let line = match &status {
        Status::Idle => string_resource(Res::string::settings_brand()),
        Status::Checking => string_resource(Res::string::update_checking()),
        Status::UpToDate => string_resource(Res::string::update_up_to_date()),
        Status::Available(r) => string_resource_formatted(Res::string::update_available(), &[&r.version]),
        Status::Downloading { done, total } => string_resource_formatted(Res::string::update_downloading(), &[&mb(*done), &mb(*total)]),
        Status::Installing if kind.restarts() => string_resource(Res::string::update_installing_restart()),
        Status::Installing => string_resource(Res::string::update_installing()),
        Status::Failed(f) => {
            let why = match f {
                Failure::Network => string_resource(Res::string::update_err_network()),
                Failure::Corrupt => string_resource(Res::string::update_err_corrupt()),
                Failure::NoPkexec => string_resource(Res::string::update_err_pkexec()),
                Failure::Denied => string_resource(Res::string::update_err_denied()),
                Failure::Install(code) => string_resource_formatted(Res::string::update_err_install(), &[code]),
                Failure::Permission => string_resource(Res::string::update_err_permission()),
                Failure::Other(text) => text.clone(),
            };
            string_resource_formatted(Res::string::update_failed(), &[&why])
        }
        Status::NeedsPermission(_) => string_resource(Res::string::update_err_permission()),
    };
    let scheme = MaterialTheme::color_scheme();
    let color = match &status {
        Status::Failed(_) | Status::NeedsPermission(_) => scheme.error,
        Status::Available(_) => scheme.primary,
        _ => scheme.on_surface_variant,
    };
    let available = status.release().cloned();
    let busy = status.busy();
    Column(
        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 12.dp()),
        content = move || {
            let (line, available, kind, status) = (line.clone(), available.clone(), kind.clone(), status.clone());
            Row(
                modifier = Modifier.fill_max_width(),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    let line = line.clone();
                    Column(
                        modifier = Modifier.weight(1.0).padding_sides(end = 16.dp()),
                        content = move || {
                            Text(format!("Sergi {}", env!("CARGO_PKG_VERSION")), style = MaterialTheme::typography().body_large);
                            Text(line.clone(), style = MaterialTheme::typography().body_medium, color = color);
                        },
                    );
                    match available.clone() {
                        Some(r) => {
                            let label = match kind {
                                Kind::Other => Res::string::update_open_page(),
                                Kind::Flatpak => Res::string::update_download_open(),
                                _ => Res::string::update_update(),
                            };
                            Button(on_click = move || updates::update(r.clone()), enabled = !busy, content = move || Text(string_resource(label.clone())));
                        }
                        None => {
                            OutlinedButton(
                                on_click = || updates::check(false),
                                enabled = !busy,
                                content = || Text(string_resource(Res::string::update_check())),
                            );
                        }
                    }
                },
            );
            if let Status::Downloading { done, total } = status {
                let share = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                LinearProgressIndicator(move || share, modifier = Modifier.fill_max_width().padding_sides(top = 8.dp()));
            }
            if let Some(r) = available.clone() {
                let page = r.page.clone();
                TextButton(
                    on_click = move || bridge().open_link(&page),
                    content = || Text(string_resource(Res::string::update_notes())),
                );
            }
        },
    );
    Toggle(
        string_resource(Res::string::update_auto()),
        String::new(),
        settings::get().update_check,
        Rc::new(|v| {
            settings::change(|s| s.update_check = v);
            if v {
                crate::updates::check(true);
            }
        }),
    );
}

/// The grid's columns, the memories.
#[kompozable]
fn GridPage() {
    let s = settings::get();
    Choice(
        string_resource(Res::string::settings_columns()),
        Some(string_resource(Res::string::settings_columns_info())),
        COLUMN_STEPS.iter().map(|c| (c.to_string(), *c == s.columns)).collect(),
        Rc::new(|i| settings::change(|s| s.columns = COLUMN_STEPS[i])),
    );
    Toggle(
        string_resource(Res::string::settings_memories()),
        string_resource(Res::string::settings_memories_info()),
        s.memories,
        Rc::new(|v| settings::change(|s| s.memories = v)),
    );
}

/// How an edit is saved.
#[kompozable]
fn EditorPage() {
    let s = settings::get();
    let names = [Res::string::settings_quality_normal(), Res::string::settings_quality_high(), Res::string::settings_quality_best()];
    Choice(
        string_resource(Res::string::settings_quality()),
        Some(string_resource(Res::string::settings_quality_info())),
        QUALITIES.iter().zip(names).map(|(q, n)| (string_resource(n), *q == s.quality)).collect(),
        Rc::new(|i| settings::change(|s| s.quality = QUALITIES[i])),
    );
    Choice(
        string_resource(Res::string::settings_save_as()),
        Some(string_resource(Res::string::settings_save_as_info())),
        vec![
            (string_resource(Res::string::settings_save_ask()), s.save_as == SaveAs::Ask),
            (string_resource(Res::string::settings_save_copy()), s.save_as == SaveAs::Copy),
            (string_resource(Res::string::settings_save_over()), s.save_as == SaveAs::Over),
        ],
        Rc::new(|i| settings::change(|s| s.save_as = [SaveAs::Ask, SaveAs::Copy, SaveAs::Over][i])),
    );
}

/// The player: its engine, gestures and subtitles.
#[kompozable]
fn VideosPage() {
    let s = settings::get();
    // (mpv's picture isn't in the window everywhere: there it has no choice to offer)
    if crate::platform::bridge().has(crate::platform::Feature::MpvPicture) {
        Choice(
            string_resource(Res::string::settings_engine()),
            Some(string_resource(Res::string::settings_engine_info())),
            vec![
                (string_resource(Res::string::settings_engine_auto()), !s.always_mpv),
                (string_resource(Res::string::settings_engine_mpv()), s.always_mpv),
            ],
            Rc::new(|i| settings::change(|s| s.always_mpv = i == 1)),
        );
    }
    Choice(
        string_resource(Res::string::settings_seek()),
        Some(string_resource(Res::string::settings_seek_info())),
        SEEK_STEPS.iter().map(|n| (string_resource_formatted(Res::string::settings_seconds(), &[&(*n as i32)]), *n == s.seek_step)).collect(),
        Rc::new(|i| settings::change(|s| s.seek_step = SEEK_STEPS[i])),
    );
    Toggle(
        string_resource(Res::string::settings_swipes()),
        string_resource(Res::string::settings_swipes_info()),
        s.swipes,
        Rc::new(|v| settings::change(|s| s.swipes = v)),
    );
    Toggle(
        string_resource(Res::string::settings_subtitles()),
        string_resource(Res::string::settings_subtitles_info()),
        s.subtitles,
        Rc::new(|v| settings::change(|s| s.subtitles = v)),
    );
    let names = [Res::string::settings_size_small(), Res::string::settings_size_normal(), Res::string::settings_size_large()];
    Choice(
        string_resource(Res::string::settings_subtitle_size()),
        None,
        SUBTITLE_SIZES.iter().zip(names).map(|(p, n)| (string_resource(n), *p == s.subtitle_size)).collect(),
        Rc::new(|i| settings::change(|s| s.subtitle_size = SUBTITLE_SIZES[i])),
    );
    SystemMpvRow();
}

/// The device "Send to device" goes to, among Konrul's paired ones (asked of Konrul as the page opens).
#[kompozable]
fn KonrulPage() {
    // (none: not answered yet)
    let status = remember(|| mutable_state_of(None::<Option<KonrulStatus>>));
    let answer = status.clone();
    LaunchedEffect((), async move {
        let s = with_context_background(Dispatchers::IO, || async { bridge().konrul_status() }).await;
        answer.set(Some(s));
    });
    let Some(status) = status.get() else { return };
    let devices = status.map(|s| s.devices).unwrap_or_default();
    if devices.is_empty() {
        Text(
            string_resource(Res::string::settings_konrul_missing()),
            color = MaterialTheme::color_scheme().on_surface_variant,
            modifier = Modifier.padding(16.dp()),
        );
        return;
    }
    Heading(string_resource(Res::string::settings_device()));
    // (a device no longer paired: automatic again)
    let chosen = settings::get().device.filter(|id| devices.iter().any(|c| c.id == *id));
    Pick(
        string_resource(Res::string::settings_device_auto()),
        string_resource(Res::string::settings_device_auto_info()),
        chosen.is_none(),
        Rc::new(|| settings::change(|s| s.device = None)),
    );
    for c in devices {
        let id = c.id.clone();
        Pick(
            c.name.clone(),
            string_resource(if c.online { Res::string::settings_device_online() } else { Res::string::device_offline() }),
            chosen.as_ref() == Some(&c.id),
            Rc::new(move || settings::change(|s| s.device = Some(id.clone()))),
        );
    }
}

#[kompozable]
pub(crate) fn Heading(text: String) {
    Text(
        text,
        color = MaterialTheme::color_scheme().primary,
        style = MaterialTheme::typography().title_small,
        modifier = Modifier.padding_sides(start = 16.dp(), end = 16.dp(), top = 24.dp(), bottom = 8.dp()),
    );
}

/// A title over a line of what it is.
#[kompozable]
fn Words(title: String, info: String) {
    Text(title, style = MaterialTheme::typography().body_large);
    // (none for a row its title says all of)
    if !info.is_empty() {
        Text(info, style = MaterialTheme::typography().body_medium, color = MaterialTheme::color_scheme().on_surface_variant);
    }
}

/// A row; tapped, `on_click` (none: only told).
#[kompozable]
pub(crate) fn Item(title: String, info: String, on_click: Option<Rc<dyn Fn()>>) {
    let mut m = Modifier.fill_max_width();
    if let Some(f) = on_click {
        m = m.clickable(on_click = move || f());
    }
    Column(modifier = m.padding_hv(16.dp(), 12.dp()), content = move || Words(title.clone(), info.clone()));
}

/// A row with a switch.
#[kompozable]
pub(crate) fn Toggle(title: String, info: String, on: bool, set: Rc<dyn Fn(bool)>) {
    let tapped = set.clone();
    Row(
        modifier = Modifier.fill_max_width().clickable(on_click = move || tapped(!on)).padding_hv(16.dp(), 12.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            let (title, info) = (title.clone(), info.clone());
            Column(modifier = Modifier.weight(1.0).padding_sides(end = 16.dp()), content = move || Words(title.clone(), info.clone()));
            Switch(on, Some(set.clone()));
        },
    );
}

/// A row with a radio button.
#[kompozable]
fn Pick(title: String, info: String, on: bool, pick: Rc<dyn Fn()>) {
    Row(
        modifier = Modifier.fill_max_width().clickable(on_click = move || pick()).padding_hv(16.dp(), 12.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            RadioButton(on, None);
            let (title, info) = (title.clone(), info.clone());
            Column(modifier = Modifier.weight(1.0).padding_sides(start = 16.dp()), content = move || Words(title.clone(), info.clone()));
        },
    );
}

/// A setting with a few values: its title, what it is, the values as chips (`pick` gets the tapped one's place).
#[kompozable]
fn Choice(title: String, info: Option<String>, values: Vec<(String, bool)>, pick: Rc<dyn Fn(usize)>) {
    Column(
        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 12.dp()),
        content = move || {
            Text(title.clone(), style = MaterialTheme::typography().body_large);
            if let Some(info) = info.clone() {
                Text(info, style = MaterialTheme::typography().body_medium, color = MaterialTheme::color_scheme().on_surface_variant);
            }
            let (values, pick) = (values.clone(), pick.clone());
            FlowRow(
                modifier = Modifier.padding_sides(top = 8.dp()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                content = move || {
                    for (i, (name, on)) in values.clone().into_iter().enumerate() {
                        let pick = pick.clone();
                        FilterChip(selected = on, on_click = move || pick(i), label = move || Text(name.clone()));
                    }
                },
            );
        },
    );
}

/// Linux: the library's folders (each removable, more added with the folder picker) and where the trash is.
#[cfg(not(target_os = "android"))]
#[kompozable]
fn LibraryRows() {
    use crate::settings::TrashMode;
    let s = settings::get();
    let picker = remember_directory_picker_launcher(on_result = |dir: Option<PlatformFile>| {
        let Some(dir) = dir else { return };
        let dir = std::path::PathBuf::from(dir.path());
        let mut now = crate::platform::library_roots();
        if !now.contains(&dir) {
            now.push(dir);
            settings::change(move |s| s.folders = now.clone());
            crate::platform::media_changed();
        }
    });
    Heading(string_resource(Res::string::settings_library()));
    Text(
        string_resource(Res::string::settings_folders()),
        style = MaterialTheme::typography().body_large,
        modifier = Modifier.padding_sides(start = 16.dp(), end = 16.dp(), top = 12.dp()),
    );
    let roots = crate::platform::library_roots();
    for root in roots.clone() {
        let rest: Vec<std::path::PathBuf> = roots.iter().filter(|r| **r != root).cloned().collect();
        Row(
            modifier = Modifier.fill_max_width().padding_sides(start = 16.dp(), end = 4.dp()),
            vertical_alignment = Alignment::CenterVertically,
            content = move || {
                Text(
                    root.display().to_string(),
                    style = MaterialTheme::typography().body_medium,
                    color = MaterialTheme::color_scheme().on_surface_variant,
                    modifier = Modifier.weight(1.0),
                );
                let rest = rest.clone();
                IconButton(
                    on_click = move || {
                        let rest = rest.clone();
                        settings::change(move |s| s.folders = rest.clone());
                        crate::platform::media_changed();
                    },
                    content = || crate::ui::tip::TipIcon(crate::ui::icons::Close(), Some(string_resource(Res::string::settings_folder_remove()))),
                );
            },
        );
    }
    TextButton(
        on_click = move || picker.launch(),
        modifier = Modifier.padding_sides(start = 4.dp()),
        content = || Text(string_resource(Res::string::settings_folder_add())),
    );
    Choice(
        string_resource(Res::string::settings_trash_place()),
        Some(string_resource(Res::string::settings_trash_usb())),
        vec![
            (string_resource(Res::string::settings_trash_per_disk()), s.trash_mode == TrashMode::PerDisk),
            (string_resource(Res::string::settings_trash_on_home()), s.trash_mode == TrashMode::OneOnHome),
        ],
        Rc::new(|i| settings::change(|s| s.trash_mode = [TrashMode::PerDisk, TrashMode::OneOnHome][i])),
    );
}

/// Linux: the system's libmpv for HEVC and VVC, which Sergi's own copy can't decode.
#[cfg(not(target_os = "android"))]
#[kompozable]
fn SystemMpvRow() {
    let s = settings::get();
    let mut info = string_resource(Res::string::settings_system_mpv_info());
    if let Some(from) = plyg_mpv::loaded_library() {
        info = format!("{info}\n{}", string_resource_formatted(Res::string::settings_system_mpv_now(), &[&from.to_string()]));
    }
    Toggle(
        string_resource(Res::string::settings_system_mpv()),
        info,
        s.system_mpv,
        Rc::new(|v| settings::change(|s| s.system_mpv = v)),
    );
}

/// (Android: Sergi's own libmpv, with the phone's HEVC decoder)
#[cfg(target_os = "android")]
#[kompozable]
fn SystemMpvRow() {}

/// (Android: the library is MediaStore's, nothing to choose)
#[cfg(target_os = "android")]
#[kompozable]
fn LibraryRows() {}
