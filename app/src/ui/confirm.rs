//! The question `platform::ask` left open, as a dialog: yes makes the change, anything else leaves it.

use crate::Res;
use crate::platform::{Confirm, answer, asked};
use kompoz::prelude::*;
use std::rc::Rc;

#[kompozable]
pub fn ConfirmDialog() {
    let Some(c) = asked() else { return };
    let (title, text, yes) = match &c {
        Confirm::DeleteForever(items) => {
            let n = items.len() as i32;
            (
                string_resource(Res::string::confirm_delete_title()),
                plural_string_resource_formatted(Res::plurals::confirm_delete_text(), n, &[&n]),
                string_resource(Res::string::delete_forever()),
            )
        }
        Confirm::Overwrite { item, .. } => (
            string_resource(Res::string::confirm_overwrite_title()),
            std::path::Path::new(&item.path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            string_resource(Res::string::save()),
        ),
    };
    AlertDialog(
        on_dismiss_request = || answer(false),
        modifier = crate::ui::glass::dialog(),
        container_color = Color::Transparent,
        tonal_elevation = 0.dp(),
        title = Some(Rc::new(move || Text(title.clone()))),
        text = Some(Rc::new(move || Text(text.clone()))),
        confirm_button = move || {
            let yes = yes.clone();
            TextButton(on_click = || answer(true), content = move || Text(yes.clone()));
        },
        dismiss_button = Some(Rc::new(|| {
            TextButton(on_click = || answer(false), content = || Text(string_resource(Res::string::cancel())));
        })),
    );
}
