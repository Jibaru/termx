//! What paths termx may touch for a preview, and how it touches them.
//!
//! - [`is_refused_path`] says, from the text alone, whether a path is on
//!   another machine or is a device: such a path is never handed to the
//!   system, not even for a `stat`.
//! - [`walk`] resolves a path one component at a time, reading each
//!   symbolic link with `readlink` and checking its target as text before
//!   following it, so that a link to `/net/host` or `\\host\share` is
//!   never followed by the system.
//! - [`is_sensitive`] says whether a path holds secrets (keys, tokens,
//!   browser profiles): such a path is only shown on an explicit click.
//! - [`FileId`] identifies a file, to tell that the one opened is the one
//!   that was granted.

use std::fs::{self, File};
use std::path::{Component, Path, PathBuf};

/// Most symbolic links followed while resolving one path, as the systems
/// allow (40 on Linux, 32 on macOS).
pub const MAX_LINK_HOPS: usize = 32;

/// Whether `path` must never be asked about, not even with a `stat`:
///
/// - on Windows, a path on another machine or a device: `\\host\share`,
///   `//host/share`, `/\host`, `\\?\...`, `\\.\...` (asking about one
///   opens an SMB connection, which hands the user's NTLM hash to that
///   machine), and the names of devices (`NUL`, `CON`, `COM1`...) in any
///   folder;
/// - on macOS and Linux, the automounter of network shares (`/net`,
///   `/Network`) and the pseudo file systems `/proc`, `/sys` and `/dev`,
///   whose files can block or never end;
/// - anywhere, a path with a NUL in it.
///
/// The path is judged as written, with `.` and `..` collapsed lexically
/// and, separately, with its percent-encoding decoded: `/tmp/../net/h` and
/// `%5C%5Chost%5Cshare` are refused.
#[must_use]
pub fn is_refused_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    if refused_text(&text) {
        return true;
    }
    match percent_decode(&text) {
        Some(decoded) if decoded != text => refused_text(&decoded),
        _ => false,
    }
}

fn refused_text(text: &str) -> bool {
    if text.contains('\0') {
        return true;
    }
    if cfg!(windows) {
        let backslashed = text.replace('/', "\\");
        if backslashed.starts_with("\\\\") {
            return true;
        }
        if backslashed.split('\\').any(is_device_name) {
            return true;
        }
        let lexical = lexical(Path::new(&backslashed));
        let lexical = lexical.to_string_lossy();
        return lexical.starts_with("\\\\") || lexical.split('\\').any(is_device_name);
    }
    let lexical = lexical(Path::new(text));
    let mut parts = lexical.components();
    lexical.has_root()
        && parts.next() == Some(Component::RootDir)
        && parts.next().is_some_and(|first| {
            let name = first.as_os_str().to_string_lossy();
            let name = if cfg!(target_os = "macos") {
                // The file systems of macOS ignore case: `/NET` is `/net`.
                fold_case(&name)
            } else {
                name.into_owned()
            };
            REFUSED_TOP_FOLDERS.contains(&name.as_str())
                || (cfg!(target_os = "macos") && name == "network")
        })
}

/// The folders at the root of macOS and Linux that are never looked into:
/// the automounter of network shares and the pseudo file systems.
const REFUSED_TOP_FOLDERS: &[&str] = &["net", "Network", "proc", "sys", "dev"];

/// `text` with its case folded as a file system that ignores case folds it:
/// lower case (Unicode, not only ASCII), and the two letters whose folding
/// lands in ASCII although they are not ASCII, the long s (`ſ`) and the
/// Kelvin sign. The names compared with it are ASCII, and no sequence of
/// other characters composes (NFC) into ASCII letters, so canonical
/// normalisation cannot make another spelling match: folding is enough.
#[must_use]
pub fn fold_case(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            '\u{17f}' => 's',
            '\u{212a}' => 'k',
            c => c,
        })
        .collect()
}

/// `path` with `.` removed and each `..` taking away the part before it,
/// without asking the system. `..` above the root stays at the root; a
/// leading `..` of a relative path stays.
#[must_use]
pub fn lexical(path: &Path) -> PathBuf {
    let mut parts: Vec<Component<'_>> = Vec::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => match parts.last() {
                Some(Component::Normal(_)) => {
                    parts.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => parts.push(part),
            },
            _ => parts.push(part),
        }
    }
    parts.iter().collect()
}

/// `%XX` sequences decoded, when there are any and they decode to text.
fn percent_decode(text: &str) -> Option<String> {
    if !text.contains('%') {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(high), Some(low)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(high << 4 | low);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

/// Whether a part of a Windows path is the name of a device, which Windows
/// opens in any folder: `NUL`, `nul.txt`, `COM1`, `CONIN$`...
fn is_device_name(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end_matches(' ');
    let upper = fold_case(stem).to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || ((upper.starts_with("COM") || upper.starts_with("LPT"))
        && upper.len() == 4
        && upper.as_bytes()[3].is_ascii_digit())
}

/// Resolves the absolute `path` as the system would, symbolic links
/// included, but one component at a time: every path on the way, and the
/// target of every link (as text, before it is followed), is checked with
/// [`is_refused_path`]. `None` when a part of it is refused or does not
/// exist, when it is not absolute, or after [`MAX_LINK_HOPS`] links.
///
/// Every part is looked at with `lstat`, never followed by the system.
#[must_use]
pub fn walk(path: &Path) -> Option<PathBuf> {
    match resolve(path) {
        Walked::Found(path) => Some(path),
        Walked::Missing | Walked::Refused => None,
    }
}

/// What [`resolve`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Walked {
    /// The path, resolved.
    Found(PathBuf),
    /// A part of it does not exist, or cannot be looked at.
    Missing,
    /// It is, or leads to, a refused place ([`is_refused_path`]), or has
    /// too many links on the way, or is not absolute.
    Refused,
}

/// [`walk`], telling a path that leads to a refused place from one that
/// does not exist.
#[must_use]
pub fn resolve(path: &Path) -> Walked {
    if !path.is_absolute() || is_refused_path(path) {
        return Walked::Refused;
    }
    let mut pending: Vec<PathBuf> = Vec::new();
    let mut current = PathBuf::new();
    push_parts(path, &mut current, &mut pending);
    let mut hops = 0;
    while let Some(part) = pending.pop() {
        if part.as_os_str() == ".." {
            current.pop();
            continue;
        }
        let next = current.join(&part);
        if is_refused_path(&next) {
            return Walked::Refused;
        }
        let Ok(metadata) = fs::symlink_metadata(&next) else {
            return Walked::Missing;
        };
        if !metadata.file_type().is_symlink() {
            current = next;
            continue;
        }
        hops += 1;
        if hops > MAX_LINK_HOPS {
            return Walked::Refused;
        }
        let Ok(target) = fs::read_link(&next) else {
            return Walked::Missing;
        };
        let Some(target) = simplify_verbatim(target) else {
            return Walked::Refused;
        };
        let joined = current.join(&target);
        if is_refused_path(&target) || is_refused_path(&joined) {
            return Walked::Refused;
        }
        if target.is_absolute() {
            current = PathBuf::new();
        } else if target.has_root() || has_prefix(&target) {
            // `\x` or `C:x`: relative to a drive, not to the folder.
            return Walked::Refused;
        }
        push_parts(&target, &mut current, &mut pending);
    }
    // No link is left on the way: the system can now spell the path as it
    // knows it (on Windows, long names for the short `RUNNER~1` ones and
    // the case of the disk), so that one file has one path.
    if cfg!(windows) {
        let spelled = crate::workspace::project::normalize(&current);
        return if is_refused_path(&spelled) {
            Walked::Refused
        } else {
            Walked::Found(spelled)
        };
    }
    Walked::Found(current)
}

/// Puts the root of `path` in `current` (when it has one) and its other
/// parts on `pending`, the first one last.
fn push_parts(path: &Path, current: &mut PathBuf, pending: &mut Vec<PathBuf>) {
    let mut rest = Vec::new();
    for part in path.components() {
        match part {
            Component::Prefix(_) | Component::RootDir => current.push(part.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => rest.push(PathBuf::from("..")),
            Component::Normal(name) => rest.push(PathBuf::from(name)),
        }
    }
    pending.extend(rest.into_iter().rev());
}

fn has_prefix(path: &Path) -> bool {
    matches!(path.components().next(), Some(Component::Prefix(_)))
}

/// The target of a link on Windows can be `\\?\C:\x`: that is `C:\x`.
/// Other verbatim forms (`\\?\UNC\...`, volumes) are refused.
fn simplify_verbatim(path: PathBuf) -> Option<PathBuf> {
    if !cfg!(windows) {
        return Some(path);
    }
    let text = path.to_str()?;
    match text.strip_prefix(r"\\?\") {
        Some(rest)
            if rest.as_bytes().get(1) == Some(&b':')
                && rest.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) =>
        {
            Some(PathBuf::from(rest))
        }
        Some(_) => None,
        None => Some(path),
    }
}

/// Whether `path` holds secrets: SSH, GnuPG and cloud credentials,
/// Kubernetes and Docker configuration, `.netrc`, Git credentials, the
/// keychains of macOS, browser profiles, and anywhere a file named like a
/// key or an environment file (`id_*`, `*.pem`, `*.key`, `.env*`). Such a
/// path is treated as outside the project: shown only on a click, with a
/// warning.
#[must_use]
pub fn is_sensitive(path: &Path, home: Option<&Path>) -> bool {
    if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("id_")
            || lower.ends_with(".pem")
            || lower.ends_with(".key")
            || lower.starts_with(".env")
        {
            return true;
        }
    }
    let Some(rest) = home.and_then(|home| path.strip_prefix(home).ok()) else {
        return false;
    };
    let parts: Vec<String> = rest
        .components()
        .map(|part| part.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    let starts = |prefix: &[&str]| {
        parts.len() >= prefix.len() && prefix.iter().zip(&parts).all(|(a, b)| *a == b)
    };
    SENSITIVE_UNDER_HOME.iter().any(|prefix| starts(prefix))
}

/// The places under the home directory that hold secrets, in lower case.
const SENSITIVE_UNDER_HOME: &[&[&str]] = &[
    &[".ssh"],
    &[".gnupg"],
    &[".aws"],
    &[".azure"],
    &[".config", "gcloud"],
    &[".kube"],
    &[".docker", "config.json"],
    &[".netrc"],
    &["_netrc"],
    &[".git-credentials"],
    &[".npmrc"],
    &[".pypirc"],
    &[".yarnrc.yml"],
    &[".config", "gh"],
    &[".config", "hub"],
    &[".config", "op"],
    &[".cargo", "credentials"],
    &[".cargo", "credentials.toml"],
    &[".gem", "credentials"],
    &[".terraform.d", "credentials.tfrc.json"],
    &[".vault-token"],
    &[".pgpass"],
    &[".my.cnf"],
    &["appdata", "roaming", "github cli"],
    &["library", "keychains"],
    &["library", "cookies"],
    &["library", "safari"],
    &["library", "application support", "google", "chrome"],
    &["library", "application support", "chromium"],
    &["library", "application support", "firefox"],
    &["library", "application support", "bravesoftware"],
    &["library", "application support", "microsoft edge"],
    &["library", "application support", "arc"],
    &[".mozilla"],
    &[".config", "google-chrome"],
    &[".config", "chromium"],
    &[".config", "bravesoftware"],
    &[".config", "microsoft-edge"],
    &["appdata", "local", "google", "chrome"],
    &["appdata", "local", "microsoft", "edge"],
    &["appdata", "local", "bravesoftware"],
    &["appdata", "roaming", "mozilla"],
];

/// What identifies a file on its volume: the device and inode on Unix, the
/// volume serial number and file index on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileId(u64, u64);

impl FileId {
    /// The identity of the file or folder at `path`, a path [`walk`] gave
    /// (no link left in it). Never follows a link.
    #[must_use]
    pub fn of_path(path: &Path) -> Option<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let metadata = fs::symlink_metadata(path).ok()?;
            Some(Self(metadata.dev(), metadata.ino()))
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            /// `FILE_FLAG_BACKUP_SEMANTICS`, to open a folder, and
            /// `FILE_FLAG_OPEN_REPARSE_POINT`, to never follow a link.
            const FLAGS: u32 = 0x0200_0000 | 0x0020_0000;
            let file = fs::OpenOptions::new()
                .access_mode(0)
                .custom_flags(FLAGS)
                .open(path)
                .ok()?;
            Self::of_file(&file)
        }
    }

    /// The identity of an open file.
    #[must_use]
    pub fn of_file(file: &File) -> Option<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let metadata = file.metadata().ok()?;
            Some(Self(metadata.dev(), metadata.ino()))
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Storage::FileSystem::{
                BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
            };
            // SAFETY: the structure is plain data that the call fills in,
            // and the handle is that of `file`, open for this whole call.
            #[allow(unsafe_code)]
            unsafe {
                let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
                if GetFileInformationByHandle(file.as_raw_handle(), &raw mut info) == 0 {
                    return None;
                }
                Some(Self(
                    u64::from(info.dwVolumeSerialNumber),
                    u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow),
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_is_ignored_where_the_file_system_ignores_it() {
        let folded = [
            "/DEV/null",
            "/NET/h",
            "/network/Servers/h",
            "/Net/h",
            "/PROC/x",
            "/ſys/x",
        ];
        for path in folded {
            assert_eq!(
                is_refused_path(Path::new(path)),
                cfg!(target_os = "macos"),
                "{path}"
            );
        }
        #[cfg(target_os = "macos")]
        assert_eq!(walk(Path::new("/DEV/null")), None);
        assert_eq!(fold_case("NET"), "net");
        assert_eq!(fold_case("\u{212a}ernel"), "kernel");
    }

    #[test]
    fn dots_are_collapsed_without_the_system() {
        assert_eq!(lexical(Path::new("/tmp/../net/h/x")), Path::new("/net/h/x"));
        assert_eq!(lexical(Path::new("/a/./b/../../c")), Path::new("/c"));
        assert_eq!(lexical(Path::new("/../../x")), Path::new("/x"));
        assert_eq!(lexical(Path::new("../x/./y")), Path::new("../x/y"));
    }

    #[test]
    fn sensitive_places_are_known() {
        let home = Path::new("/home/u");
        for path in [
            "/home/u/.ssh/config",
            "/home/u/.aws/credentials",
            "/home/u/.config/gcloud/x.json",
            "/home/u/.docker/config.json",
            "/home/u/.netrc",
            "/home/u/.git-credentials",
            "/home/u/.config/gh/hosts.yml",
            "/home/u/.cargo/credentials.toml",
            "/home/u/.cargo/credentials",
            "/home/u/.npmrc",
            "/home/u/.pypirc",
            "/home/u/.kube/config",
            "/home/u/AppData/Roaming/GitHub CLI/hosts.yml",
            "/home/u/Library/Keychains/login.keychain-db",
            "/home/u/Library/Application Support/Google/Chrome/Default/Cookies",
            "/work/app/.env",
            "/work/app/.env.local",
            "/work/app/certs/server.pem",
            "/work/app/server.key",
            "/work/app/id_ed25519",
        ] {
            assert!(is_sensitive(Path::new(path), Some(home)), "{path}");
        }
        for path in [
            "/home/u/notes.md",
            "/home/u/.docker/other.json",
            "/home/u/.cargo/config.toml",
            "/home/u/.config/ghostty/config",
            "/work/app/src/env.rs",
        ] {
            assert!(!is_sensitive(Path::new(path), Some(home)), "{path}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_to_refused_places_are_never_followed() {
        let dir = tempfile::tempdir().unwrap();
        let root = walk(&crate::workspace::project::normalize(dir.path())).unwrap();
        std::fs::create_dir(root.join("real")).unwrap();
        std::fs::write(root.join("real").join("f.md"), "x").unwrap();
        let link = |target: &str, name: &str| {
            std::os::unix::fs::symlink(target, root.join(name)).unwrap();
        };
        link("real", "ok");
        link("/net/host/share", "net");
        link("/Network/Servers/h", "network");
        link("../../../../../../../../net/h", "up-to-net");
        link("/dev/fd/0", "stdin");
        link("loop", "loop");

        assert_eq!(
            walk(&root.join("ok").join("f.md")),
            Some(root.join("real").join("f.md"))
        );
        for name in ["net", "network", "up-to-net", "stdin", "loop"] {
            assert_eq!(walk(&root.join(name).join("x")), None, "{name}");
            assert_eq!(walk(&root.join(name)), None, "{name}");
        }
        assert_eq!(walk(Path::new("relative")), None);
        assert_eq!(walk(&root.join("missing")), None);
    }

    #[test]
    fn a_file_keeps_its_identity_through_its_handle() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let id = FileId::of_path(&a).unwrap();
        assert_eq!(FileId::of_file(&File::open(&a).unwrap()), Some(id));
        assert_ne!(FileId::of_path(&b), Some(id));
        assert!(FileId::of_path(dir.path()).is_some());
    }
}
