//! People on the albums' screen: a row of faces (each person's biggest), named or not, opening their photos; a long
//! press names them. Before the models are here: a row in "more" that asks for them.

use crate::Res;
use crate::people::Person;
use crate::ui::albums::{ListRow, OnAlbum};
use crate::ui::filter::Filter;
use sergi_ai::Feature;
use kompoz::prelude::*;
use std::rc::Rc;
use std::sync::Arc;

#[kompozable]
pub fn PeopleRow(people: Arc<[Person]>, on_album: OnAlbum) {
    let renaming = remember(|| mutable_state_of(None::<(i64, String)>));
    if let Some((key, name)) = renaming.get() {
        RenameDialog(key, name, renaming.clone());
    }
    let progress = crate::people::progress();
    if progress.total > 0 && progress.done < progress.total {
        Text(
            string_resource_formatted(Res::string::people_finding(), &[&progress.done, &progress.total]),
            style = MaterialTheme::typography().label_medium,
            color = MaterialTheme::color_scheme().on_surface_variant,
            modifier = Modifier.padding_hv(24.dp(), 4.dp()),
        );
    }
    let unnamed = string_resource(Res::string::people_unnamed());
    LazyRow(
        content_padding = PaddingValues::new(16.dp(), 0.dp(), 16.dp(), 0.dp()),
        horizontal_arrangement = Arrangement::spaced_by(14.dp()),
        content = move |row: &mut LazyListScope| {
            for p in people.iter().cloned() {
                let (on, renaming, unnamed) = (on_album.clone(), renaming.clone(), unnamed.clone());
                row.item(content = move || {
                    let (p, on, renaming) = (p.clone(), on.clone(), renaming.clone());
                    let title = p.name.clone().unwrap_or(unnamed.clone());
                    let (key, t, current) = (p.key, title.clone(), p.name.clone().unwrap_or_default());
                    Column(
                        modifier = Modifier.width(84.dp()).combined_clickable(
                            on_long_click = Some(Rc::new(move || renaming.set(Some((key, current.clone())))) as Rc<dyn Fn()>),
                            on_click = move || on(Filter::Person(key), t.clone()),
                        ),
                        horizontal_alignment = Alignment::CenterHorizontally,
                        content = move || {
                            let cover = p.cover.to_string_lossy().to_string();
                            Box(
                                modifier = Modifier.size(76.dp()).clip(CircleShape).background(MaterialTheme::color_scheme().surface_container_high),
                                content = move || AsyncImage(cover.clone(), None, modifier = Modifier.fill_max_size(), content_scale = ContentScale::Crop),
                            );
                            Text(title.clone(), style = MaterialTheme::typography().label_large, max_lines = 1, modifier = Modifier.padding_sides(top = 6.dp()));
                            let n = p.photos.len() as i32;
                            Text(
                                plural_string_resource_formatted(Res::plurals::item_count(), n, &[&n]),
                                style = MaterialTheme::typography().body_small,
                                color = MaterialTheme::color_scheme().on_surface_variant,
                            );
                        },
                    );
                });
            }
        },
    );
}

#[kompozable]
fn RenameDialog(key: i64, name: String, renaming: MutableState<Option<(i64, String)>>) {
    let text = remember_keyed(key, || mutable_state_of(name.clone()));
    let (r1, r2, r3, t) = (renaming.clone(), renaming.clone(), renaming.clone(), text.clone());
    AlertDialog(
        on_dismiss_request = move || r1.set(None),
        modifier = crate::ui::glass::dialog(),
        container_color = Color::Transparent,
        tonal_elevation = 0.dp(),
        title = Some(Rc::new(|| Text(string_resource(Res::string::people_rename())))),
        text = Some(Rc::new(move || {
            let set = t.clone();
            crate::ui::field::Field(
                t.get(),
                Rc::new(move |it| set.set(it)),
                crate::ui::field::Around { placeholder: Some(string_resource(Res::string::people_name())), ..Default::default() },
                false,
            );
        })),
        confirm_button = move || {
            let (r, text) = (r2.clone(), text.clone());
            TextButton(
                on_click = move || {
                    crate::people::rename(key, &text.get());
                    r.set(None);
                },
                content = || Text(string_resource(Res::string::save())),
            );
        },
        dismiss_button = Some(Rc::new(move || {
            let r = r3.clone();
            TextButton(on_click = move || r.set(None), content = || Text(string_resource(Res::string::cancel())));
        })),
    );
}

/// "People" in the "more" list before their models are here: asks for them.
#[kompozable]
pub fn PeopleModelsRow() {
    let asking = remember(|| mutable_state_of(false));
    let a = asking.clone();
    ListRow(crate::ui::icons::People(), string_resource(Res::string::people()), None, Rc::new(move || a.set(true)));
    if !asking.get() {
        return;
    }
    let downloads = crate::downloads::downloads();
    let job = downloads.jobs.get(&Feature::People).cloned();
    let (a1, a2) = (asking.clone(), asking.clone());
    let size = format!("{} MB", (Feature::People.size() as f64 / 1_000_000.0).round() as u64);
    AlertDialog(
        on_dismiss_request = move || a1.set(false),
        modifier = crate::ui::glass::dialog(),
        container_color = Color::Transparent,
        tonal_elevation = 0.dp(),
        title = Some(Rc::new(|| Text(string_resource(Res::string::people())))),
        text = Some(Rc::new(move || {
            let (job, size) = (job.clone(), size.clone());
            Column(
                vertical_arrangement = Arrangement::spaced_by(12.dp()),
                content = move || {
                    Text(string_resource_formatted(Res::string::people_needs_models(), &[&size]));
                    match job.clone() {
                        Some(crate::downloads::Download::Running { done, total }) => {
                            let share = if total == 0 { 0.0 } else { done as f32 / total as f32 };
                            LinearProgressIndicator(move || share, modifier = Modifier.fill_max_width());
                        }
                        failed => {
                            if failed.is_some() {
                                Text(string_resource(Res::string::download_failed()), color = MaterialTheme::color_scheme().error);
                            }
                            let size = size.clone();
                            FilledTonalButton(
                                on_click = || crate::downloads::start(Feature::People),
                                content = move || Text(string_resource_formatted(Res::string::download_size(), &[&size])),
                            );
                        }
                    }
                },
            );
        })),
        confirm_button = move || {
            let a = a2.clone();
            TextButton(on_click = move || a.set(false), content = || Text(string_resource(Res::string::done())));
        },
    );
}
