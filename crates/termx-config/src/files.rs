//! Reading and writing the files of the configuration safely.
//!
//! - **Reading** takes only regular files (a symbolic link to one is
//!   fine), of at most [`MAX_FILE_BYTES`]. A FIFO, a device (`/dev/zero`), a
//!   socket or a folder is refused with an error before it is opened, so
//!   that nothing in the configuration folder can block termx or make it
//!   read without end; a file that grows past the limit while it is read is
//!   cut there and refused too.
//! - **Writing** is atomic (a new file renamed over the old one, then the
//!   folder synchronised, on Unix), keeps the permissions and, where the
//!   system allows it, the owner of the file it replaces, and writes
//!   through symbolic links, a dangling one included, so that a file kept
//!   in a dotfiles repository stays there.

use std::fs::{self, File};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

/// The largest configuration or theme file termx reads: 1 MiB. The
/// commented default file is about 10 KiB and a complete theme 2 KiB, so a
/// real file is far below it; above it is not a configuration.
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// How many links a path may go through before it is refused.
const MAX_LINKS: usize = 16;

/// What is wrong with a file that cannot be read as configuration.
fn refusal(path: &Path, what: &str) -> io::Error {
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    io::Error::new(io::ErrorKind::InvalidData, format!("{name} {what}"))
}

/// Reads the regular file at `path` as text. `Ok(None)` when there is
/// nothing at `path`.
///
/// # Errors
///
/// When it is not a regular file, is larger than [`MAX_FILE_BYTES`], is not
/// UTF-8, or cannot be read.
pub fn read_bounded(path: &Path) -> io::Result<Option<String>> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !metadata.is_file() {
        return Err(refusal(
            path,
            "is not a regular file (a folder, a device or a pipe): termx only reads files",
        ));
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Err(too_large(path));
    }
    let file = File::open(path)?;
    // Replaced by something else between the two looks.
    if !file.metadata()?.is_file() {
        return Err(refusal(path, "is not a regular file"));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(metadata.len()).unwrap_or(0));
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(too_large(path));
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| refusal(path, "is not UTF-8 text"))
}

fn too_large(path: &Path) -> io::Error {
    refusal(
        path,
        &format!(
            "is larger than {} KiB: termx does not read it",
            MAX_FILE_BYTES / 1024
        ),
    )
}

/// The file `path` stands for: the end of its chain of symbolic links,
/// which may not exist yet.
fn resolve_links(path: &Path) -> io::Result<PathBuf> {
    let mut current = path.to_owned();
    for _ in 0..MAX_LINKS {
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let target = fs::read_link(&current)?;
                current = if target.is_absolute() {
                    target
                } else {
                    current
                        .parent()
                        .map_or_else(|| target.clone(), |dir| dir.join(&target))
                };
            }
            _ => return Ok(current),
        }
    }
    Err(refusal(path, "goes through too many symbolic links"))
}

/// Writes `text` to `path` atomically. See the [module documentation](self).
///
/// Private to the crate on purpose: it writes any text, so outside the
/// crate the file is only written through [`crate::apply_patch`] and
/// [`crate::ConfigService::apply`], which check who asks (`Caller`) and
/// refuse the keys a tool may not change, and
/// [`crate::ConfigService::ensure_file`], which only writes the commented
/// default when there is no file. The doc tests of the crate root check
/// that it cannot be reached.
///
/// # Errors
///
/// When the folder cannot be created or the file written.
pub(crate) fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let target = resolve_links(path)?;
    let dir = target
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_owned);
    fs::create_dir_all(&dir)?;
    let previous = fs::metadata(&target).ok().filter(fs::Metadata::is_file);
    let name = target.file_name().map_or_else(
        || "config.toml".into(),
        |n| n.to_string_lossy().into_owned(),
    );
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        // Private until it has the permissions of the file it replaces; a
        // new file gets those of the umask, as any file the user creates.
        let mut file = create_temp(&temp, previous.is_some())?;
        file.write_all(text.as_bytes())?;
        if let Some(previous) = &previous {
            keep_owner(&file, previous);
            file.set_permissions(previous.permissions())?;
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, &target)?;
        sync_dir(&dir);
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// The temporary file of a write; only its owner can read it when
/// `private`.
fn create_temp(path: &Path, private: bool) -> io::Result<File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    match options.open(path) {
        // A leftover of a write that was interrupted.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            fs::remove_file(path)?;
            options.open(path)
        }
        other => other,
    }
}

/// Gives the new file the owner of the one it replaces, where allowed
/// (the owner of a file can always keep its own user; root can keep any).
fn keep_owner(file: &File, previous: &fs::Metadata) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let _ = std::os::unix::fs::fchown(file, Some(previous.uid()), Some(previous.gid()));
    }
    #[cfg(not(unix))]
    {
        let _ = (file, previous);
    }
}

/// Makes the rename durable: the entry of the folder is on disk too.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    {
        if let Ok(handle) = File::open(dir) {
            let _ = handle.sync_all();
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_regular_file_is_read_and_nothing_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.toml");
        assert_eq!(read_bounded(&path).unwrap(), None);
        fs::write(&path, "a = 1\n").unwrap();
        assert_eq!(read_bounded(&path).unwrap().as_deref(), Some("a = 1\n"));
    }

    #[test]
    fn a_folder_and_a_large_file_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let error = read_bounded(dir.path()).unwrap_err();
        assert!(error.to_string().contains("not a regular file"), "{error}");
        let big = dir.path().join("big.toml");
        let file = File::create(&big).unwrap();
        file.set_len(MAX_FILE_BYTES + 1).unwrap();
        let error = read_bounded(&big).unwrap_err();
        assert!(
            error.to_string().contains("larger than 1024 KiB"),
            "{error}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_and_a_device_are_refused_without_blocking() {
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("fifo.toml");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success());
        // Opening a FIFO for reading blocks until a writer comes: this
        // would hang if it were opened.
        let error = read_bounded(&fifo).unwrap_err();
        assert!(error.to_string().contains("not a regular file"), "{error}");

        let zero = dir.path().join("zero.toml");
        std::os::unix::fs::symlink("/dev/zero", &zero).unwrap();
        let error = read_bounded(&zero).unwrap_err();
        assert!(error.to_string().contains("not a regular file"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_write_keeps_the_permissions_of_the_file() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "a = 1\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        write_atomic(&path, "a = 2\n").unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(fs::read_to_string(&path).unwrap(), "a = 2\n");
        // Nothing is left behind.
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_write_goes_through_a_dangling_link() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("dotfiles").join("termx.toml");
        let link = dir.path().join("config.toml");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write_atomic(&link, "a = 1\n").unwrap();
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_to_string(&real).unwrap(), "a = 1\n");
    }
}
