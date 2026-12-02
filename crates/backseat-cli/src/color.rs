//! Resolution of `--color` to the explicit color mode of the diagnostic renderer.

use std::ffi::OsStr;
use std::io::IsTerminal;

use backseat_diagnostics::ColorMode;

use crate::args::ColorChoice;

/// The environment variable that disables color in `auto` mode if it is set to a non-empty
/// value, whatever the value is (<https://no-color.org>).
const NO_COLOR_VARIABLE: &str = "NO_COLOR";

/// The color mode for `choice` in the environment of this process: whether stderr is a terminal
/// and the value of `NO_COLOR` (see [`resolve`]).
pub(crate) fn color_mode(choice: ColorChoice) -> ColorMode {
    resolve(
        choice,
        std::io::stderr().is_terminal(),
        std::env::var_os(NO_COLOR_VARIABLE).as_deref(),
    )
}

/// The color mode for `choice`, given whether stderr is a terminal and the value of `NO_COLOR`.
///
/// `always` and `never` are explicit and ignore the environment. `auto` colors only if stderr
/// is a terminal and `NO_COLOR` is unset or empty.
fn resolve(choice: ColorChoice, stderr_is_terminal: bool, no_color: Option<&OsStr>) -> ColorMode {
    let enabled = match choice {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => stderr_is_terminal && no_color.is_none_or(OsStr::is_empty),
    };
    if enabled {
        ColorMode::Enabled
    } else {
        ColorMode::Disabled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The values of `NO_COLOR` that the tests try: unset, empty and set.
    const NO_COLOR_VALUES: [Option<&str>; 4] = [None, Some(""), Some("1"), Some("false")];

    #[test]
    fn always_and_never_ignore_the_environment() {
        for terminal in [false, true] {
            for no_color in NO_COLOR_VALUES {
                let no_color = no_color.map(OsStr::new);
                assert_eq!(
                    resolve(ColorChoice::Always, terminal, no_color),
                    ColorMode::Enabled
                );
                assert_eq!(
                    resolve(ColorChoice::Never, terminal, no_color),
                    ColorMode::Disabled
                );
            }
        }
    }

    #[test]
    fn auto_colors_only_a_terminal() {
        assert_eq!(resolve(ColorChoice::Auto, true, None), ColorMode::Enabled);
        assert_eq!(resolve(ColorChoice::Auto, false, None), ColorMode::Disabled);
    }

    #[test]
    fn auto_honors_non_empty_no_color() {
        let auto = |no_color: &str| resolve(ColorChoice::Auto, true, Some(OsStr::new(no_color)));
        assert_eq!(auto(""), ColorMode::Enabled);
        assert_eq!(auto("1"), ColorMode::Disabled);
        assert_eq!(auto("0"), ColorMode::Disabled);
        assert_eq!(auto("false"), ColorMode::Disabled);
    }
}
