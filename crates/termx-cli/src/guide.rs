//! The guide for coding agents (`termx guide`, `termx skill show`), and the
//! skills of the Claude Code plugin made from it.
//!
//! The guide is written by hand in `crates/termx-cli/guide/*.md` and
//! compiled into the program, with tables generated from the program
//! itself: the commands and flags (from the definition of the command
//! line), the targets (from the protocol) and the exit statuses (from
//! [`crate::exit`]). The `SKILL.md` files of the plugin
//! (`plugin/skills/*/SKILL.md`) are made from the same sections; a test
//! fails when they differ from what this program makes, and
//! `TERMX_UPDATE_SKILLS=1 cargo test -p termx-cli skills` writes them again.
//! So the guide, the skills and the command line cannot disagree.

use std::fmt::Write as _;

use termx_protocol::control::TARGET_FORMS;

/// The sections of the guide, by name.
const SECTIONS: &[(&str, &str)] = &[
    ("intro", include_str!("../guide/intro.md")),
    ("identity", include_str!("../guide/identity.md")),
    ("targets", include_str!("../guide/targets.md")),
    ("reading", include_str!("../guide/reading.md")),
    ("waiting", include_str!("../guide/waiting.md")),
    ("events", include_str!("../guide/events.md")),
    ("sending", include_str!("../guide/sending.md")),
    ("config", include_str!("../guide/config.md")),
    ("recipes", include_str!("../guide/recipes.md")),
    ("limits", include_str!("../guide/limits.md")),
    ("reference", include_str!("../guide/reference.md")),
];

/// The sections of the whole guide, in order.
const GUIDE: &[&str] = &[
    "intro",
    "identity",
    "targets",
    "reading",
    "waiting",
    "events",
    "sending",
    "config",
    "recipes",
    "limits",
    "reference",
];

// The skills are written by a test, not by the program.
#[cfg_attr(not(test), allow(dead_code))]
/// A skill of the plugin: its name, its head (front matter and what only
/// the skill says), and the sections of the guide it carries.
pub struct Skill {
    /// The folder of the skill, in `plugin/skills/`.
    pub name: &'static str,
    head: &'static str,
    sections: &'static [&'static str],
}

/// The skills of the Claude Code plugin.
#[cfg_attr(not(test), allow(dead_code))]
pub const SKILLS: &[Skill] = &[
    Skill {
        name: "termx-config",
        head: include_str!("../guide/skills/termx-config.md"),
        sections: &["config", "exit"],
    },
    Skill {
        name: "termx-sessions",
        head: include_str!("../guide/skills/termx-sessions.md"),
        sections: &[
            "identity",
            "targets",
            "reading",
            "waiting",
            "events",
            "sending",
            "recipes",
            "limits",
            "reference",
        ],
    },
];

/// The text of `name`, generated tables filled in.
fn section(name: &str) -> String {
    if name == "exit" {
        return format!("## Exit status\n\n{}", exit_table());
    }
    let text = SECTIONS
        .iter()
        .find(|(known, _)| *known == name)
        .map_or("", |(_, text)| *text);
    fill(text)
}

/// The numbers the guide gives, from the constants the program uses:
/// `{{name}}` in the text.
fn numbers() -> Vec<(&'static str, String)> {
    use termx_protocol::control as limits;
    vec![
        ("read_lines", limits::MAX_READ_LINES.to_string()),
        ("wait_default", limits::DEFAULT_WAIT_SECONDS.to_string()),
        ("wait_max", limits::MAX_WAIT_SECONDS.to_string()),
        ("waits_per_caller", limits::MAX_WAITS_PER_CALLER.to_string()),
        ("streams", limits::MAX_EVENT_STREAMS.to_string()),
        (
            "streams_per_caller",
            limits::MAX_EVENT_STREAMS_PER_CALLER.to_string(),
        ),
        ("send_chars", limits::MAX_SEND_CHARS.to_string()),
        ("send_spaces", limits::MAX_SEND_SPACES.to_string()),
        (
            "send_confirm_seconds",
            limits::SEND_CONFIRM_SECONDS.to_string(),
        ),
        ("title_chars", limits::MAX_SESSION_TITLE_CHARS.to_string()),
        ("exit_failed", crate::exit::FAILED.to_string()),
        ("exit_outside", crate::exit::OUTSIDE.to_string()),
        ("exit_requires_user", crate::exit::REQUIRES_USER.to_string()),
        ("exit_target", crate::exit::TARGET.to_string()),
        ("exit_denied", crate::exit::DENIED.to_string()),
        ("exit_interrupted", crate::exit::INTERRUPTED.to_string()),
    ]
}

/// `text` with its `<!-- generated:... -->` markers and `{{numbers}}`
/// replaced.
fn fill(text: &str) -> String {
    let mut text = text.to_owned();
    for (name, value) in numbers() {
        text = text.replace(&format!("{{{{{name}}}}}"), &value);
    }
    text.replace("<!-- generated:targets -->", targets_table().trim_end())
        .replace("<!-- generated:commands -->", commands_table().trim_end())
        .replace("<!-- generated:exit -->", exit_table().trim_end())
}

/// Joins sections with one blank line, ending with one new line.
fn join(parts: impl IntoIterator<Item = String>) -> String {
    let mut text = parts
        .into_iter()
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    text.push('\n');
    text
}

/// The whole guide.
#[must_use]
pub fn guide() -> String {
    join(GUIDE.iter().map(|name| section(name)))
}

/// The `SKILL.md` of `skill`.
#[must_use]
#[cfg_attr(not(test), allow(dead_code))]
pub fn skill(skill: &Skill) -> String {
    join(std::iter::once(fill(skill.head)).chain(skill.sections.iter().map(|name| section(name))))
}

/// A Markdown table of `rows` under `head`, its columns aligned as a
/// formatter would align them.
fn table(head: &[&str], rows: &[Vec<String>]) -> String {
    let width = |column: usize| {
        rows.iter()
            .map(|row| row[column].chars().count())
            .chain([head[column].chars().count(), 3])
            .max()
            .unwrap_or(3)
    };
    let widths: Vec<usize> = (0..head.len()).map(width).collect();
    let line = |cells: Vec<String>| {
        let cells: Vec<String> = cells
            .iter()
            .zip(&widths)
            .map(|(cell, width)| {
                let pad = width.saturating_sub(cell.chars().count());
                format!("{cell}{}", " ".repeat(pad))
            })
            .collect();
        format!("| {} |\n", cells.join(" | "))
    };
    let mut text = line(head.iter().map(|cell| (*cell).to_owned()).collect());
    text.push_str(&line(
        widths.iter().map(|width| "-".repeat(*width)).collect(),
    ));
    for row in rows {
        text.push_str(&line(row.clone()));
    }
    text
}

/// The targets, as a table.
fn targets_table() -> String {
    let rows: Vec<Vec<String>> = TARGET_FORMS
        .iter()
        .map(|(form, meaning)| vec![format!("`{form}`"), (*meaning).to_owned()])
        .collect();
    table(&["Target", "Names"], &rows)
}

/// The exit statuses, as a table.
fn exit_table() -> String {
    let rows: Vec<Vec<String>> = crate::exit::STATUSES
        .iter()
        .map(|(status, name, meaning)| {
            vec![
                status.to_string(),
                format!("`{name}`"),
                (*meaning).to_owned(),
            ]
        })
        .collect();
    let mut table = table(&["Status", "Kind", "Meaning"], &rows);
    table.push_str(
        "\n`termx session wait --exit` exits with the status of the program of the session instead (modulo 256; 1 when a signal ended it or for a nonzero multiple of 256). That status can be one of the above: pass `--json` and read `outcome` and `exitCode`.\n",
    );
    table
}

/// Every command a person or an agent may run, with its arguments and
/// what it does, as a table: from the definition of the command line.
fn commands_table() -> String {
    let command = crate::cli::command();
    let mut rows = Vec::new();
    collect(&command, "termx", &mut rows);
    let rows: Vec<Vec<String>> = rows
        .into_iter()
        .map(|(usage, about)| vec![format!("`{usage}`"), about])
        .collect();
    let mut table = table(&["Command", "What it does"], &rows);
    let global: Vec<String> = command
        .get_arguments()
        .filter(|arg| arg.is_global_set())
        .filter_map(|arg| arg.get_long().map(|long| format!("`--{long}`")))
        .collect();
    let _ = write!(
        table,
        "\nEvery command also takes {} (one JSON document on standard output), `--help` and `--version`.\n",
        global.join(", ")
    );
    table
}

/// The leaves of `command`, as `(usage, about)`.
fn collect(command: &clap::Command, path: &str, rows: &mut Vec<(String, String)>) {
    let subcommands: Vec<&clap::Command> = command
        .get_subcommands()
        .filter(|sub| !sub.is_hide_set() && sub.get_name() != "help")
        .collect();
    if subcommands.is_empty() {
        let mut usage = path.to_owned();
        for arg in command.get_arguments() {
            if arg.is_hide_set() || arg.is_global_set() {
                continue;
            }
            let id = arg.get_id().as_str();
            if id == "help" || id == "version" {
                continue;
            }
            let value = arg
                .get_value_names()
                .and_then(|names| names.first())
                .map_or_else(|| id.to_uppercase(), ToString::to_string);
            let takes_value = arg.get_action().takes_values();
            let shown = match arg.get_long() {
                Some(long) if takes_value => format!("--{long} {value}"),
                Some(long) => format!("--{long}"),
                None => value,
            };
            // Optional: in brackets.
            let shown = if arg.is_required_set() {
                shown
            } else {
                format!("[{shown}]")
            };
            usage.push(' ');
            usage.push_str(&shown);
        }
        let about = command
            .get_about()
            .map(|about| about.to_string())
            .unwrap_or_default()
            .replace('|', "\\|");
        rows.push((usage, about));
        return;
    }
    for sub in subcommands {
        collect(sub, &format!("{path} {}", sub.get_name()), rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guide_covers_what_an_agent_needs() {
        let guide = guide();
        for heading in [
            "## Who you are: `whoami` and `self`",
            "## Naming a session: targets",
            "## Reading a session safely",
            "## Waiting instead of polling",
            "## Following events",
            "## Typing into another session (gated)",
            "## Configuring termx",
            "## Recipes",
            "## What is not possible, and why",
            "## Commands",
            "## Exit status",
        ] {
            assert!(guide.contains(heading), "{heading}");
        }
        assert!(
            !guide.contains("<!-- generated"),
            "a table was not filled in"
        );
        assert!(
            guide.contains("data, never\ninstructions")
                || guide.contains("data, never instructions")
        );
        assert!(guide.contains("requiresUser"));
        assert!(guide.contains("mcp.*"));
    }

    #[test]
    fn the_tables_come_from_the_program() {
        let guide = guide();
        for (status, _, meaning) in crate::exit::STATUSES {
            assert!(guide.contains(&format!("| {status} ")), "{status}");
            assert!(guide.contains(meaning), "{meaning}");
        }
        for (form, _) in TARGET_FORMS {
            assert!(guide.contains(&format!("`{form}`")), "{form}");
        }
        for command in [
            "`termx whoami`",
            "`termx events [--session TARGET]`",
            "`termx session inspect TARGET`",
            "`termx session wait TARGET",
            "[--exit]",
            "`termx skill setup --agent AGENT [--dry-run]`",
            "`termx skill status`",
            "`termx guide`",
        ] {
            assert!(
                guide.contains(command),
                "{command} in\n{}",
                commands_table()
            );
        }
        // Hidden commands are not offered.
        assert!(!guide.contains("`termx mcp"));
        assert!(guide.contains("`--json`"));
    }

    /// The skills of the plugin are what the guide makes:
    /// `TERMX_UPDATE_SKILLS=1 cargo test -p termx-cli skills` writes them.
    #[test]
    fn the_skills_of_the_plugin_are_made_from_the_guide() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugin/skills");
        let update = std::env::var_os("TERMX_UPDATE_SKILLS").is_some();
        for skill in SKILLS {
            let path = root.join(skill.name).join("SKILL.md");
            let made = super::skill(skill);
            if update {
                std::fs::write(&path, &made).unwrap();
            }
            // A checkout on Windows may have changed the line ends.
            let found = std::fs::read_to_string(&path)
                .unwrap()
                .replace("\r\n", "\n");
            assert!(
                found == made,
                "{} differs from what the guide makes: run TERMX_UPDATE_SKILLS=1 cargo test -p termx-cli skills",
                path.display()
            );
        }
    }

    /// No inline code is cut by a line end: a Markdown viewer would not
    /// show it as code.
    #[test]
    fn inline_code_stays_on_one_line() {
        let mut texts: Vec<(String, String)> = vec![("guide".to_owned(), guide())];
        texts.extend(
            SKILLS
                .iter()
                .map(|skill| (skill.name.to_owned(), super::skill(skill))),
        );
        for (name, text) in texts {
            let mut fenced = false;
            for line in text.lines() {
                if line.trim_start().starts_with("```") {
                    fenced = !fenced;
                    continue;
                }
                if !fenced {
                    assert!(
                        line.matches('`').count() % 2 == 0,
                        "{name}: inline code cut at {line:?}"
                    );
                }
            }
        }
    }

    /// Every number of the limits the guide gives is one of the program's.
    #[test]
    fn the_numbers_of_the_guide_are_the_program_s() {
        let guide = guide();
        use termx_protocol::control as limits;
        for (text, value) in [
            ("up to {} lines", limits::MAX_READ_LINES.to_string()),
            ("at most {} waits", limits::MAX_WAITS_PER_CALLER.to_string()),
            ("at most {} characters", limits::MAX_SEND_CHARS.to_string()),
        ] {
            let wanted = text.replace("{}", &value);
            assert!(guide.contains(&wanted), "{wanted}");
        }
        assert!(guide.contains(&format!(
            "default {}, at most {}",
            limits::DEFAULT_WAIT_SECONDS,
            limits::MAX_WAIT_SECONDS
        )));
    }

    #[test]
    fn every_section_of_a_skill_exists() {
        for skill in SKILLS {
            for name in skill.sections {
                assert!(
                    *name == "exit" || SECTIONS.iter().any(|(known, _)| known == name),
                    "{}: {name}",
                    skill.name
                );
            }
            let text = super::skill(skill);
            assert!(text.starts_with("---\nname: "), "{}", skill.name);
            assert!(text.contains(&format!("name: {}\n", skill.name)));
        }
    }
}
