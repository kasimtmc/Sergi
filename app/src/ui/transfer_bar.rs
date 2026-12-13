//! A send through AirLink while it runs (contract §3a): the file, how many, a progress bar (waiting for the other
//! device to accept first, if it asks); then "sent" or why it
//! failed, for a few seconds.

use crate::Res;
use crate::platform::bridge;
use gallery_index::airlink::{Transfer, TransferState};
use kompoz::prelude::*;

#[kompozable]
pub fn TransferBar(transfer: Transfer, on_hide: std::rc::Rc<dyn Fn()>) {
    let finished = transfer.is_finished();
    LaunchedEffect(finished, async {
        if finished {
            delay(3000).await;
            on_hide();
        }
    });
    Surface(
        modifier = Modifier.fill_max_width(),
        tonal_elevation = 3.dp(),
        content = move || {
            Column(
                modifier = Modifier.fill_max_width().padding_hv(16.dp(), 8.dp()),
                content = || {
                    Row(
                        modifier = Modifier.fill_max_width(),
                        vertical_alignment = Alignment::CenterVertically,
                        content = || {
                            let text = match transfer.state {
                                TransferState::Done => string_resource(Res::string::sent()),
                                TransferState::Failed | TransferState::Cancelled => string_resource_formatted(
                                    Res::string::send_failed(),
                                    &[&transfer.error.clone().unwrap_or_default()],
                                ),
                                _ if transfer.awaits_approval() => {
                                    string_resource_formatted(Res::string::send_awaiting(), &[&transfer.name])
                                }
                                _ => {
                                    let (n, total) = ((transfer.files_done + 1).min(transfer.files_total) as i32, transfer.files_total as i32);
                                    string_resource_formatted(Res::string::sending(), &[&transfer.name, &n, &total])
                                }
                            };
                            Text(text, max_lines = 1, style = MaterialTheme::typography().body_medium, modifier = Modifier.weight(1.0));
                            if !finished {
                                let id = transfer.id.clone();
                                TextButton(
                                    on_click = move || bridge().cancel_transfer(&id),
                                    content = || Text(string_resource(Res::string::cancel())),
                                );
                            }
                        },
                    );
                    match transfer.fraction() {
                        Some(f) if !finished => LinearProgressIndicator(progress = move || f, modifier = Modifier.fill_max_width()),
                        None if !finished => IndeterminateLinearProgressIndicator(modifier = Modifier.fill_max_width()),
                        _ => {}
                    }
                },
            );
        },
    );
}
