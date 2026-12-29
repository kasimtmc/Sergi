//! The search screen: a text ("kedi", "deniz kenarı", "a birthday cake"), the photos with its words in them first
//! (`crate::texts`), then the photos and videos closest to it best first (the index's: `crate::search`), how far the
//! index has come while it is still making its vectors.

use crate::Res;
use crate::state::Library;
use crate::ui::grid::MediaGrid;
use crate::ui::photos::OnOpen;
use sergi_index::{GridEntry, Selection};
use kompoz::prelude::*;
use std::collections::HashMap;
use std::rc::Rc;

#[kompozable]
pub fn SearchScreen(library: Library, columns: MutableState<u32>, on_open: OnOpen, on_back: Rc<dyn Fn()>) {
    let query = remember_saveable(|| mutable_state_of(String::new()));
    // the ids found (best first), the text they were found for
    let found = remember(|| mutable_state_of((String::new(), Vec::<i64>::new())));
    let error = remember(|| mutable_state_of(None::<String>));
    let focus = remember(FocusRequester::new);
    let f = focus.clone();
    LaunchedEffect((), async move {
        f.request_focus();
    });
    // (searched a moment after the typing stops)
    let text = query.get();
    let (fd, er, all) = (found.clone(), error.clone(), library.items.clone());
    LaunchedEffect(text.clone(), async move {
        let t = text.trim().to_string();
        if t.is_empty() {
            fd.set((String::new(), Vec::new()));
            return;
        }
        delay(350).await;
        let (q, all) = (t.clone(), all.clone());
        let result = with_context_background(Dispatchers::Default, move || async move {
            // the photos with the words in them first (in the library's order), then what looks like it
            let at: HashMap<i64, usize> = all.iter().enumerate().map(|(i, m)| (m.id, i)).collect();
            let mut ids = crate::texts::find(&q);
            ids.sort_by_key(|id| at.get(id).copied().unwrap_or(usize::MAX));
            if crate::search::available() {
                let seen: std::collections::HashSet<i64> = ids.iter().copied().collect();
                ids.extend(crate::search::find(&q)?.into_iter().map(|(id, _)| id).filter(|id| !seen.contains(id)));
            }
            Ok::<_, String>(ids)
        })
        .await;
        match result {
            Ok(ids) => {
                er.set(None);
                fd.set((t, ids));
            }
            Err(e) => er.set(Some(e)),
        }
    });
    let progress = crate::search::progress();
    let items = library.items.clone();
    let konrul = library.konrul.clone();
    let (ids_text, ids) = found.get();
    // the results as the grid's entries (no day headings: best first) and the viewer's order
    let key = (std::sync::Arc::as_ptr(&items) as *const u8 as usize, ids.clone());
    let (entries, order) = remember_keyed(key, || {
        let at: HashMap<i64, usize> = items.iter().enumerate().map(|(i, m)| (m.id, i)).collect();
        let order: Vec<usize> = ids.iter().filter_map(|id| at.get(id).copied()).filter(|&i| !items[i].trashed).collect();
        (Rc::new(order.iter().map(|&i| GridEntry::Item(i)).collect::<Vec<_>>()), Rc::<[usize]>::from(order))
    });
    let selection = remember(|| mutable_state_of(Selection::default()));
    let back = on_back.clone();
    Scaffold(
        top_bar = move || {
            let (q, back, focus) = (query.clone(), back.clone(), focus.clone());
            Row(
                modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::status_bars()).padding_hv(4.dp(), 8.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    let back = back.clone();
                    IconButton(
                        on_click = move || back(),
                        content = || crate::ui::tip::TipIcon(crate::ui::icons::ArrowBack(), Some(string_resource(Res::string::back()))),
                    );
                    let set = q.clone();
                    crate::ui::field::Field(
                        q.get(),
                        Rc::new(move |it| set.set(it)),
                        crate::ui::field::Around { placeholder: Some(string_resource(Res::string::search_hint())), search: true, ..Default::default() },
                        false,
                        modifier = Modifier.weight(1.0).focus_requester(&focus),
                    );
                },
            );
        },
        content = move |padding: PaddingValues| {
            let (entries, order, on_open, columns, selection, items, konrul) =
                (entries.clone(), order.clone(), on_open.clone(), columns.clone(), selection.clone(), items.clone(), konrul.clone());
            let (ids_text, error) = (ids_text.clone(), error.get());
            Column(
                modifier = Modifier.padding_values(padding).fill_max_size(),
                content = move || {
                    let downloads = crate::downloads::downloads();
                    if !crate::search::available() {
                        // search's models aren't here: asked for here, downloaded when the user says so
                        let job = downloads.jobs.get(&sergi_ai::Feature::Search).cloned();
                        Column(
                            modifier = Modifier.fill_max_width().padding(16.dp()),
                            vertical_arrangement = Arrangement::spaced_by(12.dp()),
                            content = move || {
                                let size = format!("{} MB", (sergi_ai::Feature::Search.size() as f64 / 1_000_000.0).round() as u64);
                                Text(string_resource_formatted(Res::string::search_needs_models(), &[&size]));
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
                                            on_click = || crate::downloads::start(sergi_ai::Feature::Search),
                                            content = move || Text(string_resource_formatted(Res::string::download_size(), &[&size])),
                                        );
                                    }
                                }
                            },
                        );
                        // (the photos found by their words still shown)
                        if entries.is_empty() {
                            return;
                        }
                    }
                    if progress.total > 0 && progress.done < progress.total {
                        Text(
                            string_resource_formatted(Res::string::search_indexing(), &[&progress.done, &progress.total]),
                            style = MaterialTheme::typography().label_medium,
                            modifier = Modifier.padding_hv(16.dp(), 4.dp()),
                        );
                    }
                    if let Some(e) = error.clone() {
                        Text(string_resource_formatted(Res::string::ai_failed(), &[&e]), color = MaterialTheme::color_scheme().error, modifier = Modifier.padding_hv(16.dp(), 4.dp()));
                    }
                    if entries.is_empty() {
                        if !ids_text.is_empty() {
                            Box(
                                modifier = Modifier.fill_max_size(),
                                content_alignment = Alignment::Center,
                                content = || Text(string_resource(Res::string::search_nothing())),
                            );
                        }
                        return;
                    }
                    let order = order.clone();
                    let on_open = on_open.clone();
                    let open = Rc::new(move |x: usize| {
                        let at = order.iter().position(|&i| i == x).unwrap_or(0);
                        on_open(order.clone(), at)
                    });
                    MediaGrid(items.clone(), entries.clone(), columns.clone(), selection.clone(), open, take_focus = false, konrul = konrul.clone());
                },
            );
        },
    );
}
