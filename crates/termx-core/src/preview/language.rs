//! What a file holds, from its name and its first line: Markdown, an
//! image, source code in a language, or plain text.
//!
//! The language identifiers are those that both Shiki and highlight.js
//! know (`rust`, `typescript`, `tsx`, `python`, `bash`...), so that the
//! frontend can hand them to its highlighter as they are.

use std::path::Path;

/// The formats of images the preview shows, by their magic bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    /// PNG, and animated PNG.
    Png,
    /// JPEG.
    Jpeg,
    /// GIF.
    Gif,
    /// WebP.
    Webp,
    /// BMP.
    Bmp,
    /// Windows icon.
    Ico,
    /// AVIF.
    Avif,
    /// SVG. Recognised by its name and checked to be XML that has `<svg`.
    Svg,
}

impl ImageFormat {
    /// The media type to serve it with.
    #[must_use]
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Bmp => "image/bmp",
            Self::Ico => "image/x-icon",
            Self::Avif => "image/avif",
            Self::Svg => "image/svg+xml",
        }
    }
}

/// Whether the name of `path` says it is an image the preview shows.
#[must_use]
pub fn is_image_name(path: &Path) -> bool {
    matches!(
        extension(path).as_deref(),
        Some(
            "png"
                | "apng"
                | "jpg"
                | "jpeg"
                | "jfif"
                | "gif"
                | "webp"
                | "bmp"
                | "ico"
                | "avif"
                | "svg"
        )
    )
}

/// The format of an image from its first bytes; for SVG, from its name and
/// its start. `None` when it is not one the preview shows, whatever its
/// name says.
#[must_use]
pub fn image_format(path: &Path, head: &[u8]) -> Option<ImageFormat> {
    let starts = |magic: &[u8]| head.starts_with(magic);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if starts(b"\xff\xd8\xff") {
        Some(ImageFormat::Jpeg)
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Some(ImageFormat::Gif)
    } else if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        Some(ImageFormat::Webp)
    } else if starts(b"BM") && extension(path).as_deref() == Some("bmp") {
        Some(ImageFormat::Bmp)
    } else if starts(b"\0\0\x01\0") {
        Some(ImageFormat::Ico)
    } else if head.len() >= 12
        && &head[4..8] == b"ftyp"
        && matches!(&head[8..12], b"avif" | b"avis")
    {
        Some(ImageFormat::Avif)
    } else if extension(path).as_deref() == Some("svg") && looks_like_svg(head) {
        Some(ImageFormat::Svg)
    } else {
        None
    }
}

fn looks_like_svg(head: &[u8]) -> bool {
    let text = String::from_utf8_lossy(&head[..head.len().min(4096)]);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    (text.starts_with('<')) && text.contains("<svg")
}

/// Whether the name of `path` says it is Markdown.
#[must_use]
pub fn is_markdown(path: &Path) -> bool {
    matches!(
        extension(path).as_deref(),
        Some("md" | "markdown" | "mdown" | "mkd" | "mkdn" | "mdwn")
    )
}

/// The language of a source file, from its name, else from the
/// interpreter its first line names (`#!/usr/bin/env python3`).
#[must_use]
pub fn language(path: &Path, first_line: Option<&str>) -> Option<&'static str> {
    by_name(path)
        .or_else(|| extension(path).and_then(|ext| by_extension(&ext)))
        .or_else(|| first_line.and_then(by_shebang))
}

/// The extension of `path`, in lower case.
fn extension(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
}

fn by_name(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?;
    Some(match name {
        "Dockerfile" | "Containerfile" => "dockerfile",
        "Makefile" | "makefile" | "GNUmakefile" => "makefile",
        "CMakeLists.txt" => "cmake",
        "Cargo.lock" | "Pipfile" | "poetry.lock" => "toml",
        "Gemfile" | "Rakefile" | "Podfile" | "Vagrantfile" | "Brewfile" => "ruby",
        "Justfile" | "justfile" => "just",
        ".bashrc" | ".bash_profile" | ".bash_aliases" | ".profile" | ".zshrc" | ".zprofile"
        | ".zshenv" | "PKGBUILD" => "bash",
        ".gitconfig" | ".editorconfig" => "ini",
        _ if name.starts_with("Dockerfile.") => "dockerfile",
        _ => return None,
    })
}

fn by_extension(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "rs" => "rust",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "jsx",
        "py" | "pyi" | "pyw" => "python",
        "go" => "go",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "scala" | "sc" => "scala",
        "swift" => "swift",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "ino" => "cpp",
        "m" => "objective-c",
        "cs" => "csharp",
        "fs" | "fsx" => "fsharp",
        "rb" | "rake" | "gemspec" => "ruby",
        "php" => "php",
        "lua" => "lua",
        "pl" | "pm" => "perl",
        "r" => "r",
        "dart" => "dart",
        "ex" | "exs" => "elixir",
        "erl" | "hrl" => "erlang",
        "hs" => "haskell",
        "clj" | "cljs" | "edn" => "clojure",
        "ml" | "mli" => "ocaml",
        "zig" => "zig",
        "nim" => "nim",
        "jl" => "julia",
        "sh" | "bash" | "zsh" | "ksh" => "bash",
        "fish" => "fish",
        "ps1" | "psm1" | "psd1" => "powershell",
        "bat" | "cmd" => "bat",
        "json" | "jsonc" | "json5" | "webmanifest" => "json",
        "jsonl" | "ndjson" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "ini" | "cfg" | "conf" | "properties" => "ini",
        "xml" | "plist" | "xsd" | "xsl" | "csproj" | "fsproj" | "vcxproj" | "props" => "xml",
        "html" | "htm" | "xhtml" => "html",
        "css" => "css",
        "scss" => "scss",
        "sass" => "sass",
        "less" => "less",
        "vue" => "vue",
        "svelte" => "svelte",
        "astro" => "astro",
        "sql" => "sql",
        "graphql" | "gql" => "graphql",
        "proto" => "proto",
        "tf" | "hcl" => "hcl",
        "nix" => "nix",
        "diff" | "patch" => "diff",
        "dockerfile" => "dockerfile",
        "mk" => "makefile",
        "cmake" => "cmake",
        "tex" => "latex",
        "mdx" => "mdx",
        "md" | "markdown" | "mdown" | "mkd" | "mkdn" | "mdwn" => "markdown",
        "vim" => "viml",
        "el" => "lisp",
        "groovy" | "gradle" => "groovy",
        "sol" => "solidity",
        "wgsl" => "wgsl",
        "glsl" | "vert" | "frag" => "glsl",
        "csv" => "csv",
        _ => return None,
    })
}

/// The language of a script from its first line: `#!/bin/bash`,
/// `#!/usr/bin/env -S python3 -u`.
fn by_shebang(line: &str) -> Option<&'static str> {
    let rest = line.strip_prefix("#!")?.trim();
    let mut words = rest.split_whitespace();
    let mut program = words.next()?;
    if program.rsplit('/').next() == Some("env") {
        program = words.find(|word| !word.starts_with('-') && !word.contains('='))?;
    }
    let name = program.rsplit('/').next()?;
    // `python3.12`, `ruby3.3`, `perl5`: the version does not matter.
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    Some(match name {
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "ash" => "bash",
        "fish" => "fish",
        "python" | "pypy" => "python",
        "node" | "nodejs" | "bun" => "javascript",
        "deno" | "ts-node" | "tsx" => "typescript",
        "ruby" => "ruby",
        "perl" => "perl",
        "php" => "php",
        "lua" | "luajit" => "lua",
        "pwsh" | "powershell" => "powershell",
        "Rscript" => "r",
        "awk" | "gawk" => "awk",
        "tclsh" | "wish" => "tcl",
        "osascript" => "applescript",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_from_the_name() {
        let table = [
            ("src/main.rs", Some("rust")),
            ("a/b.TS", Some("typescript")),
            ("App.tsx", Some("tsx")),
            ("x.py", Some("python")),
            ("Dockerfile", Some("dockerfile")),
            ("Dockerfile.dev", Some("dockerfile")),
            ("Makefile", Some("makefile")),
            (".zshrc", Some("bash")),
            ("Cargo.lock", Some("toml")),
            ("notes.md", Some("markdown")),
            ("data.unknown", None),
            ("LICENSE", None),
        ];
        for (name, expected) in table {
            assert_eq!(language(Path::new(name), None), expected, "{name}");
        }
    }

    #[test]
    fn languages_from_the_first_line() {
        let table = [
            ("#!/bin/bash", Some("bash")),
            ("#!/usr/bin/env python3", Some("python")),
            ("#!/usr/bin/env -S python3.12 -u", Some("python")),
            ("#! /usr/bin/node", Some("javascript")),
            ("#!/usr/bin/env deno run", Some("typescript")),
            ("#!/usr/bin/env FOO=1 ruby", Some("ruby")),
            ("#!/opt/homebrew/bin/fish", Some("fish")),
            ("#!/usr/bin/env unknown-thing", None),
            ("not a shebang", None),
        ];
        for (line, expected) in table {
            assert_eq!(
                language(Path::new("script"), Some(line)),
                expected,
                "{line}"
            );
        }
        // The name wins over the first line.
        assert_eq!(language(Path::new("x.rb"), Some("#!/bin/sh")), Some("ruby"));
    }

    #[test]
    fn images_are_told_by_their_bytes() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        assert_eq!(
            image_format(Path::new("a.png"), png),
            Some(ImageFormat::Png)
        );
        // A PNG named otherwise is still a PNG.
        assert_eq!(
            image_format(Path::new("a.jpg"), png),
            Some(ImageFormat::Png)
        );
        assert_eq!(
            image_format(Path::new("a.jpg"), b"\xff\xd8\xff\xe0"),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(
            image_format(Path::new("a.gif"), b"GIF89a.."),
            Some(ImageFormat::Gif)
        );
        assert_eq!(
            image_format(Path::new("a.webp"), b"RIFF\0\0\0\0WEBPVP8 "),
            Some(ImageFormat::Webp)
        );
        assert_eq!(
            image_format(
                Path::new("a.svg"),
                b"<?xml version=\"1.0\"?>\n<svg xmlns=\"\">"
            ),
            Some(ImageFormat::Svg)
        );
        // Text named like an image is not one.
        assert_eq!(image_format(Path::new("a.png"), b"hello"), None);
        assert_eq!(image_format(Path::new("a.svg"), b"hello <svg"), None);
        assert!(is_image_name(Path::new("x/Y.PNG")));
        assert!(!is_image_name(Path::new("x/y.txt")));
        assert_eq!(ImageFormat::Svg.mime(), "image/svg+xml");
    }

    #[test]
    fn markdown_is_told_by_the_name() {
        assert!(is_markdown(Path::new("README.md")));
        assert!(is_markdown(Path::new("x.Markdown")));
        assert!(!is_markdown(Path::new("x.mdx")));
        assert!(!is_markdown(Path::new("md")));
    }
}
