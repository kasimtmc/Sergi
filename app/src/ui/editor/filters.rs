//! The Filters tab: each filter's look on a small copy of the photo, and the chosen one's strength.

use crate::Res;
use sergi_edit::{EditStack, Filter, History, render};
use ::image::RgbaImage;
use kompoz::prelude::*;
use crate::ui::slider::ValueSlider;
use std::sync::Arc;

pub(crate) fn label(f: Option<Filter>) -> StringResource {
    match f {
        None => Res::string::filter_none(),
        Some(Filter::Vivid) => Res::string::filter_vivid(),
        Some(Filter::Warm) => Res::string::filter_warm(),
        Some(Filter::Cool) => Res::string::filter_cool(),
        Some(Filter::Mono) => Res::string::filter_mono(),
        Some(Filter::Sepia) => Res::string::filter_sepia(),
        Some(Filter::Faded) => Res::string::filter_faded(),
        Some(Filter::Drama) => Res::string::filter_drama(),
        Some(Filter::Film) => Res::string::filter_film(),
    }
}

#[kompozable]
pub fn FilterTools(history: MutableState<History>, source: Option<Arc<RgbaImage>>) {
    // The small copy each sample is made from.
    let small: Option<Arc<RgbaImage>> = remember_keyed(source.as_ref().map_or(0, |s| Arc::as_ptr(s) as usize), || {
        source.as_ref().map(|s| Arc::new(render(s, &EditStack::default(), Some(96))))
    });
    let current = history.get().shown().clone();
    Column(
        modifier = Modifier.fill_max_width().padding_hv(8.dp(), 8.dp()),
        content = move || {
            if current.filter.is_some() {
                let (h1, h2) = (history.clone(), history.clone());
                // (one line: the name, the slider with its value on its thumb)
                Row(modifier = Modifier.fill_max_width(), vertical_alignment = Alignment::CenterVertically, content = move || {
                let (h1, h2) = (h1.clone(), h2.clone());
                Text(string_resource(Res::string::strength()), color = Color::White, modifier = Modifier.padding_hv(8.dp(), 0.dp()).width(96.dp()));
                ValueSlider(
                    current.filter_strength,
                    on_value_change = move |v| {
                        let mut h = h1.get();
                        let mut s = h.shown().clone();
                        s.filter_strength = v;
                        h.set_live(s);
                        h1.set(h);
                    },
                    on_value_change_finished = Some(std::rc::Rc::new(move || {
                        let mut h = h2.get();
                        h.commit_live();
                        h2.set(h);
                    })),
                    label = crate::ui::slider::percent(),
                    modifier = Modifier.weight(1.0),
                );
                });
            }
            let mut all: Vec<Option<Filter>> = vec![None];
            all.extend(Filter::ALL.iter().copied().map(Some));
            let (history, small, chosen) = (history.clone(), small.clone(), current.filter);
            LazyRow(
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                content = move |this: &mut LazyListScope| {
                    let (history, small) = (history.clone(), small.clone());
                    this.items_list(
                        all.clone(),
                        item_content = move |f: &Option<Filter>| {
                            let (f, history) = (*f, history.clone());
                            Sample(small.clone(), f, chosen == f, std::rc::Rc::new(move || {
                                let mut h = history.get();
                                let mut s = h.current().clone();
                                s.filter = f;
                                s.filter_strength = 1.0;
                                h.push(s);
                                history.set(h);
                            }));
                        },
                    );
                },
            );
        },
    );
}

#[kompozable]
fn Sample(small: Option<Arc<RgbaImage>>, filter: Option<Filter>, selected: bool, on_click: std::rc::Rc<dyn Fn()>) {
    let bitmap = remember_keyed((small.as_ref().map_or(0, |s| Arc::as_ptr(s) as usize), filter.map(|f| f as u8)), || {
        small.as_ref().and_then(|s| {
            let stack = EditStack { filter, ..EditStack::default() };
            let img = render(s, &stack, None);
            ImageBitmap::from_pixels(img.width() as i32, img.height() as i32, img.into_raw())
        })
    });
    Column(
        modifier = Modifier.clickable(on_click = move || on_click()),
        horizontal_alignment = Alignment::CenterHorizontally,
        content = move || {
            Box(
                modifier = Modifier
                    .size(64.dp())
                    .clip(RoundedCornerShape(8.dp()))
                    .border(if selected { 2.dp() } else { 0.dp() }, MaterialTheme::color_scheme().primary, Arc::new(RoundedCornerShape(8.dp()))),
                content = || {
                    if let Some(b) = bitmap.clone() {
                        BitmapImage(b, None, modifier = Modifier.fill_max_size(), content_scale = ContentScale::Crop);
                    }
                },
            );
            Text(string_resource(label(filter)), color = Color::White, style = MaterialTheme::typography().label_small);
        },
    );
}
