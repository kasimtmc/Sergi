//! Tooltips: a button that is only an icon tells what it does while the mouse is over it, or after a long press
//! (Material's plain tooltip, its text the icon's description).

use kompoz::graphics::ImageVector;
use kompoz::prelude::*;

/// `content` with `text` in a tooltip above it (none for an empty text).
#[kompozable]
pub fn Tip(text: String, content: impl Fn() + 'static) {
    if text.is_empty() {
        content();
        return;
    }
    TooltipBox(
        position_provider = TooltipDefaults.remember_tooltip_position_provider(TooltipAnchorPosition::Above),
        tooltip = move |scope: &dyn TooltipScope| {
            let text = text.clone();
            scope.PlainTooltip(content = move || Text(text.clone()));
        },
        state = remember_tooltip_state(),
        content = content,
    );
}

/// An icon button's icon (as [`VectorIcon`]) with its description in a tooltip; the tooltip's anchor fills the
/// button, so the mouse anywhere on it shows it.
#[kompozable]
pub fn TipIcon(
    image: ImageVector,
    description: Option<String>,
    #[default(Modifier)] modifier: Modifier,
    #[default(LocalContentColor.current())] tint: Color,
) {
    let text = description.clone().unwrap_or_default();
    Tip(text, move || {
        let (image, description, modifier) = (image.clone(), description.clone(), modifier.clone());
        Box(modifier = Modifier.fill_max_size(), content_alignment = Alignment::Center, content = move || {
            VectorIcon(image.clone(), description.clone(), modifier = modifier.clone(), tint = tint);
        });
    });
}

#[cfg(test)]
mod tests {
    /// Every icon button's call, from its name to its closing parenthesis, in the UI's sources.
    fn icon_buttons() -> Vec<(String, String)> {
        let mut found = Vec::new();
        let mut dirs = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui"))];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") || path.ends_with("tip.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                let calls = text.match_indices("IconButton(").chain(text.match_indices("IconToggleButton("));
                for (at, _) in calls {
                    let mut depth = 0;
                    let mut end = at;
                    for (i, c) in text[at..].char_indices() {
                        match c {
                            '(' => depth += 1,
                            ')' => {
                                depth -= 1;
                                if depth == 0 {
                                    end = at + i;
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    let line = text[..at].lines().count();
                    found.push((format!("{}:{line}", path.display()), text[at..=end].to_string()));
                }
            }
        }
        found
    }

    #[test]
    fn every_icon_only_button_tells_what_it_does_in_a_tooltip() {
        let buttons = icon_buttons();
        assert!(buttons.len() > 40, "{}", buttons.len());
        let bare: Vec<&String> = buttons.iter().filter(|(_, call)| call.contains("VectorIcon(")).map(|(at, _)| at).collect();
        assert!(bare.is_empty(), "icon buttons without a tooltip: {bare:#?}");
    }
}
