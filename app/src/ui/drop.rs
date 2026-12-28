//! Where photos and videos from other apps are dropped (`dragging.rs`): over the home screen and an album's. While a drag
//! that may carry them is over it, a frame and "Drop here" show; dropped, they are copied into `into` (the album's
//! folder, else Pictures/Sergi) and the library is read again.

use crate::Res;
use crate::dragging;
use kompoz::prelude::*;
use kompoz::ui::draganddrop::{DragAndDropEvent, DragAndDropTarget};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// The target: where the drop goes (its latest), whether a drag is over it, and how the copy is started.
struct Drop {
    into: Rc<RefCell<PathBuf>>,
    over: MutableState<bool>,
    take: Rc<dyn Fn(Vec<String>, PathBuf)>,
}

impl DragAndDropTarget for Drop {
    fn on_drop(&self, event: &DragAndDropEvent) -> bool {
        self.over.set(false);
        if dragging::own_drag() {
            return false;
        }
        let addresses = dragging::dropped(event);
        if addresses.is_empty() {
            return false;
        }
        (self.take)(addresses, self.into.borrow().clone());
        true
    }
    fn on_entered(&self, _: &DragAndDropEvent) {
        self.over.set(true);
    }
    fn on_exited(&self, _: &DragAndDropEvent) {
        self.over.set(false);
    }
    fn on_ended(&self, _: &DragAndDropEvent) {
        self.over.set(false);
    }
}

/// Over a screen (last in its box, filling it): the photos and videos dropped on it copied `into` that folder. It
/// takes no pointer input: what is under it is clicked and scrolled as before.
#[kompozable]
pub fn DropZone(into: PathBuf) {
    let over = remember(|| mutable_state_of(false));
    let place = remember(|| Rc::new(RefCell::new(into.clone())));
    *place.borrow_mut() = into;
    let scope = remember_coroutine_scope();
    let target: Rc<dyn DragAndDropTarget> = remember(|| {
        let scope = scope.clone();
        let take: Rc<dyn Fn(Vec<String>, PathBuf)> = Rc::new(move |addresses, dir| {
            // (Android: the files opened now, while the drop lets Sergi read them; copied on a worker)
            if cfg!(target_os = "android") {
                crate::platform::bridge().import_dropped(&addresses, &dir);
                return;
            }
            scope.launch(async move {
                let files: Vec<PathBuf> = addresses.into_iter().map(PathBuf::from).collect();
                let copied = with_context_background(Dispatchers::IO, move || async move { dragging::copy_into(&files, &dir) }).await;
                if copied > 0 {
                    crate::platform::media_changed();
                }
            });
        });
        Rc::new(Drop { into: place.clone(), over: over.clone(), take }) as Rc<dyn DragAndDropTarget>
    });
    let shown = over.get();
    Box(
        modifier = Modifier.fill_max_size().drag_and_drop_target(dragging::wanted, target.clone()),
        content = move || {
            if shown {
                let primary = MaterialTheme::color_scheme().primary;
                Box(
                    modifier = Modifier
                        .fill_max_size()
                        .padding(8.dp())
                        .border(2.dp(), primary, std::sync::Arc::new(RoundedCornerShape(16.dp())))
                        .background(primary.copy(alpha = 0.08), std::sync::Arc::new(RoundedCornerShape(16.dp()))),
                    content_alignment = Alignment::Center,
                    content = || {
                        Text(
                            string_resource(Res::string::drop_here()),
                            style = MaterialTheme::typography().title_large,
                            color = MaterialTheme::color_scheme().primary,
                        );
                    },
                );
            }
        },
    );
}
