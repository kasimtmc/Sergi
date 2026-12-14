//! The AI models' screen: each feature (background removal, selection, object removal, enhance, colorize, styles,
//! pencil, faces, search) with its size, downloaded or deleted on its own; a download's progress. Over everything
//! (opened from the editor's AI tab and from search).

use crate::Res;
use crate::downloads::{self, Download};
use crate::platform::bridge;
use gallery_ai::{Feature, Models};
use kompoz::prelude::*;
use std::sync::OnceLock;

fn open_state() -> &'static MutableState<bool> {
    static OPEN: OnceLock<MutableState<bool>> = OnceLock::new();
    OPEN.get_or_init(|| mutable_state_of(false))
}

/// Opens the screen.
pub fn open() {
    open_state().set(true);
}

/// Whether it is open (a state).
pub fn is_open() -> bool {
    open_state().get()
}

fn name(f: Feature) -> String {
    string_resource(match f {
        Feature::Background => Res::string::ai_remove_background(),
        Feature::Select => Res::string::feature_select(),
        Feature::Erase => Res::string::feature_erase(),
        Feature::Enhance => Res::string::ai_enhance(),
        Feature::Colorize => Res::string::ai_colorize(),
        Feature::Styles => Res::string::ai_styles(),
        Feature::Sketch => Res::string::ai_sketch(),
        Feature::Faces => Res::string::ai_faces(),
        Feature::Beauty => Res::string::tab_beauty(),
        Feature::Search => Res::string::search(),
        Feature::Sky => Res::string::ai_sky(),
        Feature::Text => Res::string::text_recognition(),
        Feature::People => Res::string::people(),
    })
}

/// "341 MB".
fn megabytes(bytes: u64) -> String {
    format!("{} MB", (bytes as f64 / 1_000_000.0).round() as u64)
}

#[kompozable]
pub fn ModelsScreen() {
    BackHandler(on_back = || open_state().set(false));
    let state = downloads::downloads();
    let models = Models::at(bridge().models_dir());
    Scaffold(
        top_bar = || {
            TopAppBar(
                title = || Text(string_resource(Res::string::models_title())),
                navigation_icon = || {
                    IconButton(
                        on_click = || open_state().set(false),
                        content = || VectorIcon(Icons::AutoMirrored::Filled::ArrowBack(), Some(string_resource(Res::string::back()))),
                    );
                },
            );
        },
        content = move |padding: PaddingValues| {
            let (state, models) = (state.clone(), models.clone());
            LazyColumn(
                modifier = Modifier.padding_values(padding).fill_max_size(),
                content = move |this: &mut LazyListScope| {
                    this.item(content = || {
                        Text(
                            string_resource(Res::string::models_note()),
                            style = MaterialTheme::typography().body_medium,
                            color = MaterialTheme::color_scheme().on_surface_variant,
                            modifier = Modifier.padding_hv(16.dp(), 8.dp()),
                        );
                    });
                    for f in Feature::ALL {
                        let (job, here) = (state.jobs.get(&f).cloned(), models.has(f));
                        this.item(content = move || FeatureRow(f, job.clone(), here));
                    }
                },
            );
        },
    );
}

#[kompozable]
fn FeatureRow(feature: Feature, job: Option<Download>, here: bool) {
    Column(
        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 10.dp()),
        content = move || {
            Row(
                modifier = Modifier.fill_max_width(),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    Column(
                        modifier = Modifier.weight(1.0),
                        content = move || {
                            Text(name(feature), style = MaterialTheme::typography().title_medium);
                            let note = match &job {
                                Some(Download::Failed(e)) => string_resource(if e == "download_corrupt" {
                                    Res::string::download_corrupt()
                                } else {
                                    Res::string::download_failed()
                                }),
                                _ if here => string_resource(Res::string::model_installed()),
                                _ => megabytes(feature.size()),
                            };
                            let failed = matches!(job, Some(Download::Failed(_)));
                            Text(
                                note,
                                style = MaterialTheme::typography().body_small,
                                color = if failed { MaterialTheme::color_scheme().error } else { MaterialTheme::color_scheme().on_surface_variant },
                            );
                        },
                    );
                    match &job {
                        Some(Download::Running { .. }) => {}
                        _ if here => {
                            TextButton(
                                on_click = move || downloads::delete(feature),
                                content = || Text(string_resource(Res::string::delete())),
                            );
                        }
                        _ => {
                            FilledTonalButton(
                                on_click = move || downloads::start(feature),
                                content = move || {
                                    Text(string_resource_formatted(Res::string::download_size(), &[&megabytes(feature.size())]))
                                },
                            );
                        }
                    }
                },
            );
            if let Some(Download::Running { done, total }) = job.clone() {
                let share = if total == 0 { 0.0 } else { done as f32 / total as f32 };
                LinearProgressIndicator(
                    move || share,
                    modifier = Modifier.fill_max_width().padding_sides(top = 8.dp()),
                );
                Text(
                    format!("{} / {}", megabytes(done), megabytes(total)),
                    style = MaterialTheme::typography().label_small,
                    color = MaterialTheme::color_scheme().on_surface_variant,
                );
            }
        },
    );
}
