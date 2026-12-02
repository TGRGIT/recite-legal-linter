//! The configured linter, kept between calls.

use std::cell::RefCell;

use wasm_bindgen::JsError;

use recite::config::Config;
use recite::{Host, Linter};

use crate::js;

/// A configured [`Linter`], held between calls.
///
/// Parsing the settings and compiling the reporter alternation is most of the cost of
/// linting a small document — an order of magnitude more than scanning it. The settings
/// panel changes rarely and the file changes often, so the last one is kept. One entry:
/// there is one settings panel.
struct Compiled {
    key: (String, i32),
    linter: Linter,
}

thread_local! {
    static COMPILED: RefCell<Option<Compiled>> = const { RefCell::new(None) };
}

pub(crate) fn with_compiled<T>(
    config_toml: &str,
    current_year: i32,
    f: impl FnOnce(&Linter) -> T,
) -> Result<T, JsError> {
    COMPILED.with(|cell| {
        let mut slot = cell.borrow_mut();
        let key = (config_toml.to_string(), current_year);
        if slot.as_ref().map(|c| &c.key) != Some(&key) {
            let config = Config::parse_str(config_toml, None).map_err(js)?;
            // The page reads the year from `new Date()`; this target has no clock of its
            // own, and `recite::Host` is how that fact is carried. Clamped because it
            // arrives as a number from JavaScript.
            let host = Host::in_year(current_year.clamp(1600, 3000));
            *slot = Some(Compiled {
                key,
                linter: Linter::new(config, host),
            });
        }
        Ok(f(&slot.as_ref().expect("just populated").linter))
    })
}
