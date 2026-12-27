//! Google Fonts for a watermark: the families by popularity, each name in its own letters; searched, filtered by
//! kind, by Turkish letters, by what is downloaded. A tap downloads a family (then uses it), or uses one downloaded.

use crate::Res;
use crate::gfonts::{self, Catalog, Category, Family, Install};
use kompoz::prelude::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Show {
    All,
    Kind(Category),
    Turkish,
    Downloaded,
}

const SHOWS: [Show; 8] = [
    Show::All,
    Show::Kind(Category::Sans),
    Show::Kind(Category::Serif),
    Show::Kind(Category::Display),
    Show::Kind(Category::Handwriting),
    Show::Kind(Category::Mono),
    Show::Turkish,
    Show::Downloaded,
];

fn show_name(s: Show) -> StringResource {
    match s {
        Show::All => Res::string::gf_all(),
        Show::Kind(Category::Sans) => Res::string::gf_sans(),
        Show::Kind(Category::Serif) => Res::string::gf_serif(),
        Show::Kind(Category::Display) => Res::string::gf_display(),
        Show::Kind(Category::Handwriting) => Res::string::gf_handwriting(),
        Show::Kind(Category::Mono) => Res::string::gf_mono(),
        Show::Turkish => Res::string::gf_turkish(),
        Show::Downloaded => Res::string::gf_downloaded(),
    }
}

fn kind_name(c: Category) -> StringResource {
    show_name(Show::Kind(c))
}

/// The page: `on_pick` gets the family chosen (downloaded by then); `on_back` leaves.
#[kompozable]
pub fn FontPicker(chosen: Option<String>, on_pick: Rc<dyn Fn(String)>, on_back: Rc<dyn Fn()>) {
    let query = remember(|| mutable_state_of(String::new()));
    let show = remember(|| mutable_state_of(Show::All));
    // a family asked for while it downloads: used once it is there
    let waiting = remember(|| mutable_state_of(None::<String>));
    let asked = waiting.get();
    // (watching downloads only while one is awaited: the list isn't laid out again for every preview)
    let version = if asked.is_some() { gfonts::version() } else { 0 };
    let (w, pick) = (waiting.clone(), on_pick.clone());
    LaunchedEffect((asked.clone(), version), async move {
        if let Some(name) = asked
            && gfonts::install_state(&name) == Install::Done
        {
            w.set(None);
            pick(name);
        }
    });
    let back = on_back.clone();
    BackHandler(on_back = move || back());
    Column(
        modifier = Modifier.fill_max_size().background(Color::Black),
        content = move || {
            Row(
                modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::status_bars()).padding_hv(4.dp(), 4.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = {
                    let back = on_back.clone();
                    move || {
                        let back = back.clone();
                        IconButton(
                            on_click = move || back(),
                            content = || crate::ui::tip::TipIcon(crate::ui::icons::ArrowBack(), Some(string_resource(Res::string::back())), tint = Color::White),
                        );
                        Text(string_resource(Res::string::wm_google_fonts()), color = Color::White, style = MaterialTheme::typography().title_large);
                    }
                },
            );
            let q = query.clone();
            StringOutlinedTextField(
                q.get(),
                move |v: String| q.set(v),
                modifier = Modifier.fill_max_width().padding_hv(16.dp(), 4.dp()),
                placeholder = Some(Rc::new(|| Text(string_resource(Res::string::gf_search()))) as Rc<dyn Fn()>),
                leading_icon = Some(Rc::new(|| VectorIcon(crate::ui::icons::Search(), None)) as Rc<dyn Fn()>),
                single_line = true,
            );
            let sh = show.clone();
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()).padding_hv(16.dp(), 6.dp()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                content = move || {
                    for s in SHOWS {
                        let sh = sh.clone();
                        let on = sh.get() == s;
                        FilterChip(selected = on, on_click = move || sh.set(s), label = move || Text(string_resource(show_name(s))));
                    }
                },
            );
            match gfonts::catalog() {
                Catalog::Loading => Box(
                    modifier = Modifier.fill_max_width().weight(1.0),
                    content_alignment = Alignment::Center,
                    content = || IndeterminateCircularProgressIndicator(),
                ),
                Catalog::Failed => Box(
                    modifier = Modifier.fill_max_width().weight(1.0),
                    content_alignment = Alignment::Center,
                    content = || Text(string_resource(Res::string::gf_failed()), color = Color::White),
                ),
                Catalog::Ready(all) => {
                    let needle = query.get().to_lowercase();
                    let installed = if show.get() == Show::Downloaded { gfonts::installed() } else { Vec::new() };
                    let list: Vec<Family> = all
                        .iter()
                        .filter(|f| needle.is_empty() || f.name.to_lowercase().contains(&needle))
                        .filter(|f| match show.get() {
                            Show::All => true,
                            Show::Kind(c) => f.category == c,
                            Show::Turkish => f.latin_ext,
                            Show::Downloaded => installed.contains(&f.name),
                        })
                        .cloned()
                        .collect();
                    let (chosen, on_pick, waiting) = (chosen.clone(), on_pick.clone(), waiting.clone());
                    LazyColumn(
                        modifier = Modifier.fill_max_width().weight(1.0),
                        content_padding = PaddingValues::new(0.dp(), 4.dp(), 0.dp(), 24.dp()),
                        content = move |this: &mut LazyListScope| {
                            for f in list.clone() {
                                let (chosen, on_pick, waiting) = (chosen.clone(), on_pick.clone(), waiting.clone());
                                this.item(content = move || FamilyRow(f.clone(), chosen.as_deref() == Some(f.name.as_str()), on_pick.clone(), waiting.clone()));
                            }
                        },
                    );
                }
            }
        },
    );
}

#[kompozable]
fn FamilyRow(family: Family, chosen: bool, on_pick: Rc<dyn Fn(String)>, waiting: MutableState<Option<String>>) {
    let _ = gfonts::version();
    let look = gfonts::font_family(&family.name, false);
    let install = gfonts::install_state(&family.name);
    let f = family.clone();
    Row(
        modifier = Modifier
            .fill_max_width()
            .clickable(on_click = move || match gfonts::install_state(&f.name) {
                Install::Done => on_pick(f.name.clone()),
                Install::Busy => {}
                _ => {
                    waiting.set(Some(f.name.clone()));
                    gfonts::install(&f);
                }
            })
            .padding_hv(20.dp(), 12.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            Column(
                modifier = Modifier.weight(1.0),
                content = {
                    let (family, look) = (family.clone(), look.clone());
                    move || {
                        // its name in its own letters (the app's until they come)
                        Text(
                            family.name.clone(),
                            color = if look.is_some() { Color::White } else { Color::White.copy(alpha = 0.5) },
                            font_size = 24.sp(),
                            font_family = look.clone(),
                            max_lines = 1,
                        );
                        let mut kind = string_resource(kind_name(family.category));
                        if family.latin_ext {
                            kind.push_str(&format!(" · {} ✓", string_resource(Res::string::gf_turkish())));
                        }
                        Text(kind, color = Color::White.copy(alpha = 0.55), style = MaterialTheme::typography().body_small);
                    }
                },
            );
            match install {
                Install::Busy => IndeterminateCircularProgressIndicator(modifier = Modifier.size(24.dp())),
                Install::Done if chosen => VectorIcon(crate::ui::icons::CheckCircle(), None, tint = super::tiles::ACCENT),
                Install::Done => VectorIcon(crate::ui::icons::Check(), None, tint = Color::White.copy(alpha = 0.7)),
                Install::Failed => VectorIcon(crate::ui::icons::ErrorOutline(), None, tint = MaterialTheme::color_scheme().error),
                Install::No => VectorIcon(crate::ui::icons::Download(), Some(string_resource(Res::string::gf_download())), tint = Color::White.copy(alpha = 0.7)),
            }
        },
    );
}
