//! A one-line text field editing a value held elsewhere (a state, the settings, an edit): KompozR's state-based
//! field, which holds its own text, kept in step with `value` both ways.

use kompoz::prelude::*;
use std::rc::Rc;

/// What goes around the text.
#[derive(Clone, Default)]
pub struct Around {
    pub label: Option<String>,
    pub placeholder: Option<String>,
    /// The search icon before the text.
    pub search: bool,
}

/// A one-line field showing `value`; each change the user makes told to `on_change` (outlined, or filled).
#[kompozable]
pub fn Field(value: String, on_change: Rc<dyn Fn(String)>, around: Around, outlined: bool, #[default(Modifier)] modifier: Modifier) {
    let state = remember(|| TextFieldState::new(&value));
    let echoes = remember(|| Rc::new(std::cell::RefCell::new(Echoes::default())));
    let typed = state.text();
    // (the value changed elsewhere: shown; one the field told coming back, maybe late while more is typed: not)
    let (shown, wanted, heard) = (state.clone(), value.clone(), echoes.clone());
    LaunchedEffect(value.clone(), async move {
        if !heard.borrow_mut().is_echo(&wanted) && shown.text() != wanted {
            shown.set_text_and_place_cursor_at_end(&wanted);
        }
    });
    // (typed: told)
    let (told, now, telling) = (on_change.clone(), typed.clone(), echoes.clone());
    LaunchedEffect(typed.clone(), async move {
        if now != value {
            telling.borrow_mut().told(&now);
            told(now);
        }
    });
    let label = around.label.map(|l| Rc::new(move |_: &dyn TextFieldLabelScope| Text(l.clone())) as TextFieldLabel);
    let placeholder = around.placeholder.map(|p| Rc::new(move || Text(p.clone())) as Rc<dyn Fn()>);
    let leading_icon = around.search.then(|| Rc::new(|| VectorIcon(crate::ui::icons::Search(), None)) as Rc<dyn Fn()>);
    if outlined {
        OutlinedTextField(
            state,
            modifier = modifier,
            label = label,
            placeholder = placeholder,
            leading_icon = leading_icon,
            line_limits = TextFieldLineLimits::SingleLine,
        );
    } else {
        TextField(
            state,
            modifier = modifier,
            label = label,
            placeholder = placeholder,
            leading_icon = leading_icon,
            line_limits = TextFieldLineLimits::SingleLine,
        );
    }
}

/// The values a field told, until each comes back as its value: one that comes back is the field's own (shown
/// already, or older than what is typed now), any other was changed elsewhere.
#[derive(Default)]
struct Echoes {
    told: Vec<String>,
}

impl Echoes {
    fn told(&mut self, text: &str) {
        self.told.push(text.to_string());
    }

    /// Whether `value` is one the field told (forgotten with those before it); else what was told is forgotten.
    fn is_echo(&mut self, value: &str) -> bool {
        match self.told.iter().position(|t| t == value) {
            Some(i) => {
                self.told.drain(..=i);
                true
            }
            None => {
                self.told.clear();
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Echoes;

    #[test]
    fn a_value_told_coming_back_late_is_not_shown_again_over_what_is_typed() {
        let mut e = Echoes::default();
        e.told("d");
        e.told("de");
        e.told("den");
        // ("de" comes back while "den" is typed: the field keeps "den")
        assert!(e.is_echo("de"));
        assert!(e.is_echo("den"));
        // (cleared elsewhere: shown)
        assert!(!e.is_echo(""));
        assert!(!e.is_echo("d"));
    }
}
