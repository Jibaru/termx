//! Themes: the colours of the window and of the terminal, by role.
//!
//! A theme is a TOML file in the `themes` folder next to `config.toml`,
//! named after the theme (`themes/solarized.toml` is `theme =
//! "solarized"`). Two are built in: `termx-dark`, the default, and
//! `termx-light`, which `theme = "system"` uses while the system is in
//! light mode. Every key a theme leaves out keeps the value of the built-in
//! theme of the same `appearance`, so a theme can change one colour.
//!
//! Colours are opaque, `#rrggbb` or `#rgb`. A theme that draws text below
//! 4.5:1 against its background, or a mark below 3:1, is used, with a
//! warning that names the roles: the rules are those the built-in palette
//! is tested against (`apps/desktop/src/theme/palette.test.ts`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The built-in themes: their name and their file.
pub const BUILTIN_THEMES: &[(&str, &str)] = &[
    ("termx-dark", include_str!("themes/termx-dark.toml")),
    ("termx-light", include_str!("themes/termx-light.toml")),
];

/// The theme termx uses without a configuration.
pub const DEFAULT_DARK: &str = "termx-dark";
/// The theme `theme = "system"` uses in light mode.
pub const DEFAULT_LIGHT: &str = "termx-light";

/// Whether a theme is light or dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    /// Light text on a dark background.
    #[default]
    Dark,
    /// Dark text on a light background.
    Light,
}

macro_rules! roles {
    (
        $(#[$file_meta:meta])* file $file:ident,
        $(#[$resolved_meta:meta])* resolved $resolved:ident,
        { $( $(#[doc = $doc:literal])* $field:ident ),* $(,)? }
    ) => {
        $(#[$file_meta])*
        #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        #[serde(default)]
        pub struct $file {
            $(
                $(#[doc = $doc])*
                #[serde(skip_serializing_if = "Option::is_none")]
                pub $field: Option<String>,
            )*
        }

        $(#[$resolved_meta])*
        #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub struct $resolved {
            $(
                $(#[doc = $doc])*
                pub $field: String,
            )*
        }

        impl $file {
            /// The names of the roles, as written in a theme file.
            pub const ROLES: &'static [&'static str] = &[$(stringify!($field)),*];

            /// The colour given to each role, by name.
            #[must_use]
            pub fn entries(&self) -> Vec<(&'static str, Option<&str>)> {
                vec![$((stringify!($field), self.$field.as_deref())),*]
            }

            /// These colours, with `base` for every role left out.
            #[must_use]
            pub fn over(&self, base: &$resolved) -> $resolved {
                $resolved {
                    $($field: self.$field.as_deref().map_or_else(
                        || base.$field.clone(),
                        |colour| normalise_colour(colour).unwrap_or_else(|_| base.$field.clone()),
                    ),)*
                }
            }
        }

        impl $resolved {
            /// The colour of the role `name` (as written in a theme file).
            #[must_use]
            pub fn get(&self, name: &str) -> Option<&str> {
                match name {
                    $(stringify!($field) => Some(&self.$field),)*
                    _ => None,
                }
            }
        }
    };
}

roles! {
    /// The colours of the window. Each key is a role; see the
    /// documentation of each.
    file UiColors,
    /// The colours of the window, every role set.
    resolved Palette,
    {
        /// Behind everything: the main area and the terminal.
        bg,
        /// The sidebar and the pane headers.
        surface,
        /// Menus and dialogs.
        surface_raised,
        /// A row under the pointer.
        hover,
        /// The row of the session in the focused pane.
        selected,
        /// Lines between areas.
        border,
        /// Lines that must be seen: fields, focused outlines.
        border_strong,
        /// Marks that carry meaning without a colour of their own.
        indicator,
        /// Text.
        text,
        /// Secondary text.
        text_muted,
        /// Links, focus, selection, the primary button.
        accent,
        /// Behind white text: the primary button.
        accent_strong,
        /// Something is on its way: starting, working, the progress a
        /// program reports.
        info,
        /// It went well: running, exited cleanly, done.
        success,
        /// It went wrong: an error code, a failure, a program that reported
        /// an error.
        danger,
        /// Behind white text: the destructive button.
        danger_strong,
        /// It runs, but something is off.
        warning,
        /// It cannot go on without the user (a permission, a sign-in, an
        /// answer): the loudest colour.
        attention,
        /// Text on `attention`.
        attention_text,
        /// Behind a row that waits for the user: a tint of `attention`.
        attention_bg,
        /// Nothing to report: dormant, unknown.
        muted,
        /// The icon of a Claude Code session.
        kind_claude,
        /// The icon of a shell session.
        kind_shell,
        /// The icon of a background command.
        kind_background,
        /// Behind an informative banner.
        info_bg,
        /// Behind a warning banner.
        warning_bg,
        /// Text on `warning_bg`.
        warning_text,
        /// Behind an error banner.
        danger_bg,
        /// Text on `danger_bg`.
        danger_text,
        /// The preview: behind the line a link pointed at.
        line_highlight,
        /// The preview: behind a match of the search.
        find_match,
        /// The preview: behind the match the search is on.
        find_match_active,
        /// The preview: behind lines that just changed on disk, for a moment.
        flash,
        /// Behind the added lines of a diff.
        diff_add_bg,
        /// Behind the removed lines of a diff.
        diff_del_bg,
        /// The mark (+) of an added line of a diff: green, whatever the
        /// accent is.
        diff_add,
        /// The mark (-) of a removed line of a diff: red.
        diff_remove,
        /// Markdown: headings.
        md_heading,
        /// Markdown: inline code.
        md_code,
        /// Markdown: behind code.
        md_code_bg,
        /// Markdown: the bar of a quote.
        md_quote,
        /// Code: keywords.
        syntax_keyword,
        /// Code: strings.
        syntax_string,
        /// Code: comments.
        syntax_comment,
        /// Code: numbers.
        syntax_number,
        /// Code: names of functions.
        syntax_function,
        /// Code: names of types.
        syntax_type,
        /// Code: constants and literals.
        syntax_constant,
        /// Code: tags of markup.
        syntax_tag,
        /// Code: attributes and properties.
        syntax_attribute,
    }
}

roles! {
    /// The colours of the terminal: its surfaces and the 16 ANSI colours.
    file TerminalColors,
    /// The colours of the terminal, every role set.
    resolved TerminalPalette,
    {
        /// Behind the text.
        background,
        /// Text that has no colour of its own.
        foreground,
        /// The cursor.
        cursor,
        /// The character under a block cursor.
        cursor_accent,
        /// Behind selected text.
        selection_background,
        /// Behind selected text while the terminal does not have the focus.
        selection_inactive_background,
        /// ANSI colour 0.
        black,
        /// ANSI colour 1.
        red,
        /// ANSI colour 2.
        green,
        /// ANSI colour 3.
        yellow,
        /// ANSI colour 4.
        blue,
        /// ANSI colour 5.
        magenta,
        /// ANSI colour 6.
        cyan,
        /// ANSI colour 7.
        white,
        /// ANSI colour 8.
        bright_black,
        /// ANSI colour 9.
        bright_red,
        /// ANSI colour 10.
        bright_green,
        /// ANSI colour 11.
        bright_yellow,
        /// ANSI colour 12.
        bright_blue,
        /// ANSI colour 13.
        bright_magenta,
        /// ANSI colour 14.
        bright_cyan,
        /// ANSI colour 15.
        bright_white,
    }
}

/// A theme file, as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
#[schemars(title = "termx theme")]
pub struct ThemeFile {
    /// The name of the theme, for the settings. Defaults to the name of
    /// the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether the theme is dark or light.
    ///
    /// Every colour the theme leaves out is taken from the built-in theme
    /// of the same appearance: termx-dark or termx-light.
    pub appearance: Appearance,
    /// The colours of the window.
    pub ui: UiColors,
    /// The colours of the terminal.
    pub terminal: TerminalColors,
}

/// A theme with every colour set: what the window paints with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedTheme {
    /// The name termx knows it by: that of its file.
    pub id: String,
    /// The name to show.
    pub name: String,
    /// Dark or light.
    pub appearance: Appearance,
    /// Whether it ships with termx.
    pub builtin: bool,
    /// The colours of the window.
    pub ui: Palette,
    /// The colours of the terminal.
    pub terminal: TerminalPalette,
}

/// Reads `text` as an opaque colour and writes it `#rrggbb`, lower case.
///
/// # Errors
///
/// What is wrong, for the user.
pub fn normalise_colour(text: &str) -> Result<String, String> {
    let trimmed = text.trim();
    let Some(hex) = trimmed.strip_prefix('#') else {
        return Err(format!(
            "\"{trimmed}\" is not a colour: write it #rrggbb, such as #1a1a1a"
        ));
    };
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "\"{trimmed}\" is not a colour: only 0-9 and a-f may follow the #"
        ));
    }
    match hex.len() {
        6 => Ok(format!("#{}", hex.to_ascii_lowercase())),
        3 => Ok(hex.chars().fold(String::from("#"), |mut out, c| {
            out.push(c.to_ascii_lowercase());
            out.push(c.to_ascii_lowercase());
            out
        })),
        4 | 8 => Err(format!(
            "\"{trimmed}\" has an alpha channel: termx draws opaque colours only, write #rrggbb"
        )),
        _ => Err(format!(
            "\"{trimmed}\" is not a colour: write it #rrggbb, such as #1a1a1a"
        )),
    }
}

/// The relative luminance of a `#rrggbb` colour, as WCAG defines it.
#[must_use]
pub fn luminance(colour: &str) -> f64 {
    let channel = |start: usize| {
        let value = colour
            .get(start..start + 2)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            .map_or(0.0, |v| f64::from(v) / 255.0);
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
}

/// The WCAG contrast ratio of two `#rrggbb` colours, from 1 to 21.
#[must_use]
pub fn contrast(a: &str, b: &str) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    let (light, dark) = if x > y { (x, y) } else { (y, x) };
    (light + 0.05) / (dark + 0.05)
}

/// The roles icons and marks are drawn in (3:1 against [`ICON_BACKGROUNDS`]).
pub const ICON_ROLES: &[&str] = &[
    "indicator",
    "accent",
    "info",
    "success",
    "danger",
    "warning",
    "attention",
    "muted",
    "kind_claude",
    "kind_shell",
    "kind_background",
];

/// The backgrounds icons are drawn on.
pub const ICON_BACKGROUNDS: &[&str] = &["surface", "selected", "hover", "bg", "attention_bg"];

/// The backgrounds text is drawn on (4.5:1 for `text` and `text_muted`).
pub const TEXT_BACKGROUNDS: &[&str] = &[
    "surface",
    "selected",
    "hover",
    "surface_raised",
    "attention_bg",
];

/// The roles text of the preview is drawn in: code, Markdown, diffs
/// (4.5:1 against [`CODE_BACKGROUNDS`]).
pub const CODE_TEXT_ROLES: &[&str] = &[
    "text",
    "text_muted",
    "accent",
    "md_heading",
    "md_code",
    "syntax_keyword",
    "syntax_string",
    "syntax_comment",
    "syntax_number",
    "syntax_function",
    "syntax_type",
    "syntax_constant",
    "syntax_tag",
    "syntax_attribute",
    "diff_add",
    "diff_remove",
];

/// The backgrounds that text of the preview is drawn on.
pub const CODE_BACKGROUNDS: &[&str] = &[
    "bg",
    "surface",
    "surface_raised",
    "md_code_bg",
    "line_highlight",
    "find_match",
    "find_match_active",
    "flash",
    "diff_add_bg",
    "diff_del_bg",
];

/// A pair of colours below the contrast it needs.
#[derive(Debug, Clone, PartialEq)]
pub struct ContrastProblem {
    /// The role drawn (`ui.text`, `terminal.foreground`, or `white`).
    pub fore: String,
    /// The role drawn on (`ui.surface`).
    pub back: String,
    /// The contrast it has.
    pub ratio: f64,
    /// The contrast it needs.
    pub needed: f64,
}

impl std::fmt::Display for ContrastProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} on {} has a contrast of {:.2}:1, below {}:1",
            self.fore, self.back, self.ratio, self.needed
        )
    }
}

/// The pairs of `theme` below the contrast they need.
#[must_use]
pub fn contrast_problems(theme: &ResolvedTheme) -> Vec<ContrastProblem> {
    let ui = &theme.ui;
    let colour = |role: &str| -> String {
        if role == "white" {
            "#ffffff".to_owned()
        } else {
            ui.get(role).unwrap_or("#000000").to_owned()
        }
    };
    let name = |role: &str| {
        if role == "white" {
            "white text".to_owned()
        } else {
            format!("ui.{role}")
        }
    };
    let mut problems = Vec::new();
    let mut check = |fore: &str, back: &str, needed: f64| {
        let ratio = contrast(&colour(fore), &colour(back));
        if ratio < needed {
            problems.push(ContrastProblem {
                fore: name(fore),
                back: name(back),
                ratio,
                needed,
            });
        }
    };
    for back in ICON_BACKGROUNDS {
        for fore in ICON_ROLES {
            check(fore, back, 3.0);
        }
    }
    for back in TEXT_BACKGROUNDS {
        for fore in ["text", "text_muted"] {
            check(fore, back, 4.5);
        }
    }
    for back in CODE_BACKGROUNDS {
        for fore in CODE_TEXT_ROLES {
            check(fore, back, 4.5);
        }
    }
    for (fore, back) in [
        ("diff_add", "diff_add_bg"),
        ("diff_remove", "diff_del_bg"),
        ("warning", "find_match_active"),
        ("md_quote", "bg"),
    ] {
        check(fore, back, 3.0);
    }
    for (fore, back) in [
        ("attention_text", "attention"),
        ("white", "accent_strong"),
        ("white", "danger_strong"),
        ("warning_text", "warning_bg"),
        ("danger_text", "danger_bg"),
        ("text", "info_bg"),
    ] {
        check(fore, back, 4.5);
    }
    let terminal = &theme.terminal;
    for (fore, value, needed) in [
        ("foreground", &terminal.foreground, 4.5),
        ("cursor", &terminal.cursor, 3.0),
    ] {
        let ratio = contrast(value, &terminal.background);
        if ratio < needed {
            problems.push(ContrastProblem {
                fore: format!("terminal.{fore}"),
                back: "terminal.background".to_owned(),
                ratio,
                needed,
            });
        }
    }
    problems
}

/// Whether `name` can name a theme file: letters, digits, `-`, `_` and `.`,
/// not starting with a dot.
#[must_use]
pub fn is_valid_theme_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// The theme file of the built-in theme `name`.
#[must_use]
pub fn builtin_source(name: &str) -> Option<&'static str> {
    BUILTIN_THEMES
        .iter()
        .find(|(builtin, _)| *builtin == name)
        .map(|(_, source)| *source)
}

/// The built-in theme `name`, resolved.
///
/// # Panics
///
/// If a built-in theme file is not valid, which a test rules out.
#[must_use]
pub fn builtin(name: &str) -> Option<ResolvedTheme> {
    let source = builtin_source(name)?;
    let file: ThemeFile = toml_edit::de::from_str(source).expect("the built-in themes are tested");
    let empty_ui = Palette::default();
    let empty_terminal = TerminalPalette::default();
    Some(ResolvedTheme {
        id: name.to_owned(),
        name: file.name.clone().unwrap_or_else(|| name.to_owned()),
        appearance: file.appearance,
        builtin: true,
        ui: file.ui.over(&empty_ui),
        terminal: file.terminal.over(&empty_terminal),
    })
}

/// The built-in theme a theme of `appearance` takes its missing colours from.
#[must_use]
pub fn base_of(appearance: Appearance) -> ResolvedTheme {
    let name = match appearance {
        Appearance::Dark => DEFAULT_DARK,
        Appearance::Light => DEFAULT_LIGHT,
    };
    builtin(name).unwrap_or_else(|| unreachable!("the built-in themes exist"))
}

/// `file`, the theme `id`, resolved over the built-in theme of its appearance.
#[must_use]
pub fn resolve(id: &str, file: &ThemeFile) -> ResolvedTheme {
    let base = base_of(file.appearance);
    ResolvedTheme {
        id: id.to_owned(),
        name: file.name.clone().unwrap_or_else(|| id.to_owned()),
        appearance: file.appearance,
        builtin: false,
        ui: file.ui.over(&base.ui),
        terminal: file.terminal.over(&base.terminal),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_themes_set_every_colour_and_keep_every_contrast() {
        for (name, source) in BUILTIN_THEMES {
            let file: ThemeFile = toml_edit::de::from_str(source).unwrap();
            for (role, colour) in file.ui.entries().into_iter().chain(file.terminal.entries()) {
                let colour = colour.unwrap_or_else(|| panic!("{name} has no {role}"));
                assert_eq!(normalise_colour(colour).unwrap(), colour, "{name}.{role}");
            }
            let theme = builtin(name).unwrap();
            assert_eq!(theme.name, *name);
            assert_eq!(contrast_problems(&theme), vec![], "{name}");
        }
        assert_eq!(builtin(DEFAULT_DARK).unwrap().appearance, Appearance::Dark);
        assert_eq!(
            builtin(DEFAULT_LIGHT).unwrap().appearance,
            Appearance::Light
        );
    }

    #[test]
    fn colours_are_opaque_hex() {
        assert_eq!(normalise_colour("#ABCDEF").unwrap(), "#abcdef");
        assert_eq!(normalise_colour(" #fa0 ").unwrap(), "#ffaa00");
        assert!(normalise_colour("#ff000080").unwrap_err().contains("alpha"));
        assert!(normalise_colour("#f008").unwrap_err().contains("alpha"));
        assert!(normalise_colour("red").unwrap_err().contains("#rrggbb"));
        assert!(normalise_colour("#ggg").unwrap_err().contains("0-9"));
        assert!(normalise_colour("#12345").is_err());
    }

    #[test]
    fn contrast_is_the_wcag_ratio() {
        assert!((contrast("#ffffff", "#000000") - 21.0).abs() < 1e-9);
        assert!((contrast("#777777", "#777777") - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_partial_theme_keeps_the_colours_of_its_appearance() {
        let file = ThemeFile {
            appearance: Appearance::Light,
            ui: UiColors {
                accent: Some("#123456".to_owned()),
                ..UiColors::default()
            },
            ..ThemeFile::default()
        };
        let theme = resolve("mine", &file);
        let light = builtin(DEFAULT_LIGHT).unwrap();
        assert_eq!(theme.ui.accent, "#123456");
        assert_eq!(theme.ui.bg, light.ui.bg);
        assert_eq!(theme.terminal, light.terminal);
        assert_eq!(theme.name, "mine");
        assert!(!theme.builtin);
    }

    #[test]
    fn a_theme_written_before_the_diff_roles_gets_green_and_red_diffs() {
        // A theme of an older termx: it changes success and danger, and
        // knows nothing of diff_add and diff_remove.
        let file: ThemeFile = toml_edit::de::from_str(
            "appearance = \"dark\"\n[ui]\nsuccess = \"#3d96ff\"\ndanger = \"#ff00ff\"\n",
        )
        .unwrap();
        let theme = resolve("old", &file);
        let dark = builtin(DEFAULT_DARK).unwrap();
        assert_eq!(theme.ui.diff_add, dark.ui.diff_add);
        assert_eq!(theme.ui.diff_remove, dark.ui.diff_remove);
        assert!(
            contrast_problems(&theme)
                .iter()
                .all(|p| !p.fore.starts_with("ui.diff"))
        );
    }

    #[test]
    fn a_theme_below_the_contrast_rules_is_reported_role_by_role() {
        let file = ThemeFile {
            ui: UiColors {
                text_muted: Some("#333333".to_owned()),
                ..UiColors::default()
            },
            terminal: TerminalColors {
                foreground: Some("#111111".to_owned()),
                ..TerminalColors::default()
            },
            ..ThemeFile::default()
        };
        let problems = contrast_problems(&resolve("dim", &file));
        assert!(
            problems
                .iter()
                .any(|p| p.fore == "ui.text_muted" && p.back == "ui.surface")
        );
        assert!(problems.iter().any(|p| p.fore == "terminal.foreground"));
        assert!(problems.iter().all(|p| p.ratio < p.needed));
        assert!(problems[0].to_string().contains(":1"));
    }

    #[test]
    fn theme_names_cannot_leave_the_themes_folder() {
        assert!(is_valid_theme_name("solarized-dark_2.1"));
        for name in ["", "../x", "a/b", "a\\b", ".hidden", "x y"] {
            assert!(!is_valid_theme_name(name), "{name}");
        }
    }
}
