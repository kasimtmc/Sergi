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
    let typed = state.text();
    // (the value changed elsewhere: shown)
    let (shown, wanted) = (state.clone(), value.clone());
    LaunchedEffect(value.clone(), async move {
        if shown.text() != wanted {
            shown.set_text_and_place_cursor_at_end(&wanted);
        }
    });
    // (typed: told)
    let (told, now) = (on_change.clone(), typed.clone());
    LaunchedEffect(typed.clone(), async move {
        if now != value {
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
