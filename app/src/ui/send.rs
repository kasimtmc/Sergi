//! "Send to device" through Konrul (docs/konrul-contract.md): to the computer or phone chosen in the settings, else straight to the one device online, a sheet to
//! pick when there are several, Konrul's own choice when none is online (it says why if it can't).

use crate::Res;
use crate::platform::bridge;
use sergi_index::MediaItem;
use sergi_index::konrul::{KonrulStatus, SendTarget, send_target, send_target_to};
use kompoz::prelude::*;
use std::rc::Rc;

/// Whether the button shows: Konrul is there with a paired device.
pub fn can_send(status: &Option<KonrulStatus>) -> bool {
    status.as_ref().is_some_and(|s| send_target(s) != SendTarget::Hidden)
}

/// What the button does; `pick` opens the sheet.
pub fn send(status: &Option<KonrulStatus>, items: &[MediaItem], pick: &dyn Fn()) {
    let Some(s) = status else { return };
    match send_target_to(s, crate::settings::get().device.as_deref()) {
        SendTarget::Hidden => {}
        SendTarget::Direct(id) => bridge().send_to_device(items, Some(&id)),
        SendTarget::Fallback => bridge().send_to_device(items, None),
        SendTarget::Pick => pick(),
    }
}

#[kompozable]
pub fn DeviceSheet(status: KonrulStatus, items: Vec<MediaItem>, on_done: Rc<dyn Fn()>) {
    let dismiss = on_done.clone();
    crate::ui::glass::GlassSheet(
        dismiss,
        content = move || {
            Column(
                modifier = Modifier.fill_max_width().padding_sides(start = 24.dp(), end = 24.dp(), bottom = 32.dp()),
                content = || {
                    Text(string_resource(Res::string::choose_device()), style = MaterialTheme::typography().title_medium);
                    for c in status.devices.clone() {
                        let (items, done, id, phone) = (items.clone(), on_done.clone(), c.id.clone(), c.is_phone());
                        let offline = string_resource(Res::string::device_offline());
                        ListItem(
                            headline_content = { let n = c.name.clone(); move || Text(n.clone()) },
                            supporting_content = if c.online { None } else { Some(Rc::new(move || Text(offline.clone())) as Rc<dyn Fn()>) },
                            leading_content = Some(Rc::new(move || VectorIcon(if phone { crate::ui::icons::Smartphone() } else { crate::ui::icons::Computer() }, None)) as Rc<dyn Fn()>),
                            colors = ListItemDefaults.colors(container_color = Color::Transparent),
                            modifier = Modifier.clickable(on_click = move || {
                                bridge().send_to_device(&items, Some(&id));
                                done();
                            }),
                        );
                    }
                },
            );
        },
    );
}
