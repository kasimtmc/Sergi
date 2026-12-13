//! A wide window's sidebar: the home screen's tabs down the left, search and settings at its foot (the phone's pill
//! and top buttons in their place on a narrow one).

use crate::Res;
use kompoz::prelude::*;
use std::rc::Rc;

/// The window's width in dp.
#[kompozable]
pub fn window_width_dp() -> f32 {
    let density = LocalDensity.current();
    let px = LocalWindowInfo.current().container_size().width as f32;
    px / density.density
}

/// The sidebar: `tabs` (their icon and name) with `tab` the chosen one.
#[kompozable]
pub fn Rail(tab: MutableState<i32>, tabs: Vec<(ImageVector, String)>, on_search: Rc<dyn Fn()>, on_settings: Rc<dyn Fn()>) {
    NavigationRail(
        container_color = Color::Transparent,
        content = move || {
            Spacer(modifier = Modifier.height(16.dp()));
            for (i, (icon, name)) in tabs.clone().into_iter().enumerate() {
                let t = tab.clone();
                let label = name.clone();
                NavigationRailItem(
                    selected = tab.get() == i as i32,
                    on_click = move || t.set(i as i32),
                    icon = move || VectorIcon(icon.clone(), None),
                    label = Some(Rc::new(move || Text(label.clone()))),
                );
            }
            Spacer(modifier = Modifier.weight(1.0));
            let (search, settings) = (on_search.clone(), on_settings.clone());
            NavigationRailItem(
                selected = false,
                on_click = move || search(),
                icon = || VectorIcon(Icons::Filled::Search(), None),
                label = Some(Rc::new(|| Text(string_resource(Res::string::search())))),
            );
            NavigationRailItem(
                selected = false,
                on_click = move || settings(),
                icon = || VectorIcon(Icons::Filled::Settings(), None),
                label = Some(Rc::new(|| Text(string_resource(Res::string::settings())))),
            );
            Spacer(modifier = Modifier.height(16.dp()));
        },
    );
}
