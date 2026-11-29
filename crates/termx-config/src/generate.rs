//! What is generated from the schema: the commented default file and the
//! reference of `docs/configuration.md`.

use serde_json::Value as Json;

use super::keys::{ACTIONS, Platform};
use super::load::config_schema;

/// The order of the properties of an object schema.
fn order(schema: &Json) -> Vec<String> {
    let mut keys: Vec<String> = schema
        .get("x-termx-order")
        .and_then(Json::as_array)
        .map(|keys| {
            keys.iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if let Some(properties) = schema.get("properties").and_then(Json::as_object) {
        for key in properties.keys() {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
    }
    keys
}

/// An option of the schema, flattened.
pub(crate) struct Leaf<'s> {
    /// `font.size`.
    pub path: String,
    /// The last part of the path.
    pub name: String,
    /// The resolved schema.
    pub schema: &'s Json,
    /// The title.
    pub title: String,
    /// The description, possibly empty.
    pub description: String,
    /// The default, as JSON.
    pub default: Json,
}

/// The sections of the schema in order (`""` first, for the top level),
/// each with its options. The key bindings are left out: they are listed
/// from [`ACTIONS`].
pub(crate) fn sections() -> Vec<(String, String, Vec<Leaf<'static>>)> {
    let root: &'static Json = config_schema();
    let root_resolved = resolve_static(root);
    let mut top = Vec::new();
    let mut sections = Vec::new();
    for key in order(root_resolved) {
        let Some(property) = root_resolved.get("properties").and_then(|p| p.get(&key)) else {
            continue;
        };
        let resolved = resolve_static(property);
        let title = text(property, "title").unwrap_or_else(|| key.clone());
        if key == "keybindings" {
            sections.push((key, title, Vec::new()));
            continue;
        }
        if resolved.get("properties").is_some() {
            let defaults = property.get("default").cloned().unwrap_or(Json::Null);
            let mut leaves = Vec::new();
            for name in order(resolved) {
                let Some(child) = resolved.get("properties").and_then(|p| p.get(&name)) else {
                    continue;
                };
                leaves.push(leaf(&key, &name, child, defaults.get(&name).cloned()));
            }
            sections.push((key, title, leaves));
        } else {
            top.push(leaf("", &key, property, None));
        }
    }
    let mut all = vec![(String::new(), String::new(), top)];
    all.extend(sections);
    all
}

fn resolve_static(node: &'static Json) -> &'static Json {
    let root: &'static Json = config_schema();
    let mut node = node;
    for _ in 0..8 {
        let Some(pointer) = node
            .get("$ref")
            .and_then(Json::as_str)
            .and_then(|r| r.strip_prefix('#'))
        else {
            break;
        };
        match root.pointer(pointer) {
            Some(target) => node = target,
            None => break,
        }
    }
    node
}

fn text(schema: &Json, key: &str) -> Option<String> {
    schema.get(key).and_then(Json::as_str).map(str::to_owned)
}

fn leaf(
    section: &str,
    name: &str,
    property: &'static Json,
    default: Option<Json>,
) -> Leaf<'static> {
    let schema = resolve_static(property);
    Leaf {
        path: super::validate::join(section, name),
        name: name.to_owned(),
        schema,
        title: text(property, "title").unwrap_or_else(|| name.to_owned()),
        description: text(property, "description").unwrap_or_default(),
        default: default
            .or_else(|| property.get("default").cloned())
            .unwrap_or(Json::Null),
    }
}

/// The choices of an enum schema, with their descriptions.
pub(crate) fn choices(schema: &Json) -> Vec<(String, String)> {
    if let Some(branches) = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Json::as_array)
    {
        return branches
            .iter()
            .filter_map(|branch| {
                let value = branch.get("const").and_then(Json::as_str)?;
                Some((
                    value.to_owned(),
                    text(branch, "description").unwrap_or_default(),
                ))
            })
            .collect();
    }
    schema
        .get("enum")
        .and_then(Json::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Json::as_str)
                .map(|v| (v.to_owned(), String::new()))
                .collect()
        })
        .unwrap_or_default()
}

/// A JSON value as TOML.
pub(crate) fn toml_repr(value: &Json) -> String {
    match value {
        Json::String(s) => toml_edit::Value::from(s.as_str())
            .to_string()
            .trim()
            .to_owned(),
        Json::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else {
                let f = n.as_f64().unwrap_or_default();
                if f.fract() == 0.0 {
                    format!("{f:.1}")
                } else {
                    f.to_string()
                }
            }
        }
        Json::Bool(b) => b.to_string(),
        Json::Array(items) => {
            let inner: Vec<String> = items.iter().map(toml_repr).collect();
            format!("[{}]", inner.join(", "))
        }
        Json::Object(_) | Json::Null => String::new(),
    }
}

fn wrap(text: &str, width: usize, prefix: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split("\n\n") {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if !line.is_empty() && prefix.len() + line.len() + 1 + word.len() > width {
                lines.push(format!("{prefix}{line}"));
                line.clear();
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            lines.push(format!("{prefix}{line}"));
        }
        lines.push(prefix.trim_end().to_owned());
    }
    while lines.last().is_some_and(|l| l.trim() == prefix.trim()) {
        lines.pop();
    }
    lines
}

fn sentence(title: &str) -> String {
    if title.ends_with('.') {
        title.to_owned()
    } else {
        format!("{title}.")
    }
}

/// The text of a new `config.toml` for `platform`: every option, commented
/// out, with its documentation and its default.
#[must_use]
pub fn default_file(platform: Platform) -> String {
    let mut out = String::from(
        "# The configuration of termx.\n\
         #\n\
         # Every option is listed below with its default, commented out: remove the\n\
         # \"#\" in front of an option to change it. termx applies a change as soon as\n\
         # the file is saved. A file with an error is not used: termx keeps the\n\
         # settings it had, and says what is wrong and where.\n\
         #\n\
         # Reference: https://github.com/Jibaru/termx/blob/main/docs/configuration.md\n\
         # Schema: https://github.com/Jibaru/termx/blob/main/docs/config.schema.json\n\n",
    );
    for (section, title, leaves) in sections() {
        if section == "keybindings" {
            out.push_str(&format!("\n# {}\n[keybindings]\n", sentence(&title)));
            let property = config_schema().pointer("/properties/keybindings");
            if let Some(description) = property.and_then(|p| text(p, "description")) {
                out.push_str(&wrap(&description, 78, "# ").join("\n"));
                out.push('\n');
            }
            for action in ACTIONS {
                let chord = action.default_on(platform).unwrap_or("none");
                out.push_str(&format!(
                    "#\n# {}.\n# {} = \"{chord}\"\n",
                    action.label, action.key
                ));
            }
            continue;
        }
        if !section.is_empty() {
            out.push_str(&format!("\n# {}\n[{section}]\n", sentence(&title)));
        }
        for (index, leaf) in leaves.iter().enumerate() {
            if index > 0 {
                out.push_str("#\n");
            }
            out.push_str(&format!("# {}\n", sentence(&leaf.title)));
            if !leaf.description.is_empty() {
                out.push_str(&wrap(&leaf.description, 78, "# ").join("\n"));
                out.push('\n');
            }
            for (value, description) in choices(leaf.schema) {
                let line = if description.is_empty() {
                    format!("\"{value}\"")
                } else {
                    format!("\"{value}\": {description}")
                };
                out.push_str(&wrap(&line, 78, "#   ").join("\n"));
                out.push('\n');
            }
            let value = toml_repr(&leaf.default);
            if leaf.name == "version" {
                out.push_str(&format!("{} = {value}\n", leaf.name));
            } else {
                out.push_str(&format!("# {} = {value}\n", leaf.name));
            }
        }
    }
    out
}

fn cell(text: &str) -> String {
    text.replace('|', "\\|")
        .replace("\n\n", "<br><br>")
        .replace('\n', " ")
}

fn range(schema: &Json) -> Option<String> {
    let min = schema.get("minimum").and_then(Json::as_f64);
    let max = schema.get("maximum").and_then(Json::as_f64);
    let n = |v: f64| {
        if v.fract() == 0.0 {
            format!("{}", v as i64)
        } else {
            v.to_string()
        }
    };
    match (min, max) {
        (Some(min), Some(max)) => Some(format!("From {} to {}.", n(min), n(max))),
        _ => None,
    }
}

/// The reference of every option, in Markdown, for `docs/configuration.md`.
#[must_use]
pub fn reference_markdown() -> String {
    let mut out = String::new();
    for (section, title, leaves) in sections() {
        if section == "keybindings" {
            out.push_str("### Key bindings: `[keybindings]`\n\n");
            out.push_str("| Key | Action | macOS | Windows and Linux |\n");
            out.push_str("| --- | --- | --- | --- |\n");
            for action in ACTIONS {
                let show = |chord: Option<&str>| {
                    chord.map_or_else(|| "none".to_owned(), |c| format!("`{c}`"))
                };
                let scope = match action.scope {
                    super::keys::Scope::OutsideTerminal => " (outside the terminal)",
                    super::keys::Scope::Preview => " (in the preview)",
                    super::keys::Scope::Global => "",
                };
                out.push_str(&format!(
                    "| `{}` | {}{scope} | {} | {} |\n",
                    action.key,
                    cell(action.label),
                    show(action.macos),
                    show(action.other)
                ));
            }
            out.push('\n');
            continue;
        }
        if section.is_empty() {
            out.push_str("### Top level\n\n");
        } else {
            out.push_str(&format!("### {title}: `[{section}]`\n\n"));
        }
        out.push_str("| Key | Default | Description |\n| --- | --- | --- |\n");
        for leaf in leaves {
            let mut description = format!("**{}.**", leaf.title.trim_end_matches('.'));
            if !leaf.description.is_empty() {
                description.push(' ');
                description.push_str(&leaf.description);
            }
            let choices = choices(leaf.schema);
            if !choices.is_empty() {
                let listed: Vec<String> = choices
                    .iter()
                    .map(|(value, about)| {
                        if about.is_empty() {
                            format!("`\"{value}\"`")
                        } else {
                            format!("`\"{value}\"`: {}", about.trim_end_matches('.'))
                        }
                    })
                    .collect();
                description.push_str(&format!(" One of {}.", listed.join("; ")));
            }
            if let Some(range) = range(leaf.schema) {
                description.push(' ');
                description.push_str(&range);
            }
            let default = toml_repr(&leaf.default);
            out.push_str(&format!(
                "| `{}` | `{}` | {} |\n",
                leaf.path,
                cell(&default),
                cell(&description)
            ));
        }
        out.push('\n');
    }
    out
}
