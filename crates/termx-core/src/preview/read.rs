//! Reading a granted path for its preview, within limits: only regular
//! files and folders, a bounded amount of each, never blocking on a pipe
//! or a device.

use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::path::Path;
use std::time::UNIX_EPOCH;

use serde::Serialize;

use super::PreviewError;
use super::guard::{self, FileId};
use super::language::{self, ImageFormat};
use super::media::{self, Dimensions};

/// Most of a text file that is shown. A larger file is shown up to there,
/// marked [`truncated`](Preview::truncated).
pub const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;

/// Largest image that is shown.
pub const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

/// Most entries of a folder that are listed.
pub const MAX_ENTRIES: usize = 2000;

/// How much of the start of a file is looked at to tell text from binary
/// data: a NUL byte in it means binary, as Git decides.
pub const BINARY_SNIFF_BYTES: usize = 8192;

/// Largest PDF document that is served to the webview, which draws it.
pub const MAX_PDF_BYTES: u64 = 64 * 1024 * 1024;

/// How much of the start of an image is read for its size: the frame header
/// of a JPEG comes after its metadata (EXIF, a thumbnail, colour profiles).
pub const IMAGE_HEADER_BYTES: u64 = 256 * 1024;

/// How much of a file or folder a preview reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Most bytes of text.
    pub text_bytes: u64,
    /// Most entries of a folder that are listed. Up to [`MAX_ENTRIES`] are
    /// read and sorted, and the first `entries` of them kept.
    pub entries: usize,
}

impl Limits {
    /// The preview pane: [`MAX_TEXT_BYTES`] and [`MAX_ENTRIES`].
    pub const FULL: Self = Self {
        text_bytes: MAX_TEXT_BYTES,
        entries: MAX_ENTRIES,
    };
}

/// What a preview shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewKind {
    /// Markdown, to render.
    Markdown,
    /// Source code in [`Preview::language`].
    Code,
    /// An image, at [`Preview::image_url`].
    Image,
    /// Text in no known language.
    Text,
    /// Something that is not text: only its size is shown.
    Binary,
    /// A folder, with its [`entries`](Preview::entries).
    Directory,
    /// A PDF document, which the webview draws itself from the bytes of
    /// [`Previews::pdf`](super::Previews::pdf).
    Pdf,
}

/// How the text of a preview was decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TextEncoding {
    /// UTF-8, the usual case, with or without a byte order mark.
    Utf8,
    /// UTF-16, little endian, from its byte order mark.
    Utf16le,
    /// UTF-16, big endian, from its byte order mark.
    Utf16be,
}

/// What an entry of a folder is. A symbolic link is not followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EntryKind {
    /// A regular file.
    File,
    /// A folder.
    Directory,
    /// A symbolic link.
    Symlink,
    /// A pipe, a socket or a device.
    Other,
}

/// One entry of a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirEntry {
    /// Its name.
    pub name: String,
    /// What it is.
    pub kind: EntryKind,
}

/// The preview of a granted path, as the frontend shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    /// The absolute path.
    pub path: String,
    /// The path as it is shown: relative to the project, or with `~`.
    pub display_path: String,
    /// What it shows.
    pub kind: PreviewKind,
    /// The language to highlight, for code (and `markdown` for Markdown).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<&'static str>,
    /// The text, for Markdown, code and text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// How the text was decoded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding: Option<TextEncoding>,
    /// Some bytes of the text were not valid in its encoding, and were
    /// replaced by U+FFFD: the text shown is not exactly the file.
    pub lossy: bool,
    /// Only part of the text (up to [`MAX_TEXT_BYTES`]) or of the folder
    /// (up to [`MAX_ENTRIES`]) is shown, or the image is too large to be
    /// shown at all.
    pub truncated: bool,
    /// The size of the file, in bytes. 0 for a folder.
    pub size_bytes: u64,
    /// Where the webview loads the image from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    /// The entries of a folder: folders first, then by name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<DirEntry>>,
    /// When it last changed, in milliseconds since 1970.
    pub modified_at: u64,
    /// What the file holds, as a media type, when its first bytes say:
    /// `image/png`, `application/pdf`, `video/mp4`, `audio/mpeg`,
    /// `application/zip`... Never for text or folders.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_type: Option<&'static str>,
    /// The size of an image in pixels, as its header says. Not for SVG and
    /// AVIF.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<Dimensions>,
}

/// What is read of a file: its kind and, for an image, its format.
pub(crate) struct ReadOutcome {
    pub(crate) preview: Preview,
    pub(crate) image: Option<ImageFormat>,
}

/// Opens `path`, which must still be what was granted: a regular file
/// with no symbolic link left on the way to it. Never blocks on a pipe or
/// a device swapped in since.
pub(crate) fn open_regular(
    path: &Path,
    identity: Option<FileId>,
) -> Result<(File, Metadata), PreviewError> {
    check_unchanged(path)?;
    let metadata = fs::symlink_metadata(path).map_err(PreviewError::from_io)?;
    if !metadata.file_type().is_file() {
        return Err(PreviewError::NotPermitted(
            "termx only previews regular files and folders",
        ));
    }
    let file = open_no_follow(path).map_err(PreviewError::from_io)?;
    let metadata = file.metadata().map_err(PreviewError::from_io)?;
    if !metadata.is_file() {
        return Err(PreviewError::NotPermitted(
            "termx only previews regular files and folders",
        ));
    }
    check_identity(identity, FileId::of_file(&file))?;
    Ok((file, metadata))
}

/// Fails unless `path` still resolves to itself, walked one component at
/// a time ([`guard::walk`]): a folder on the way that was replaced by a
/// symbolic link since the path was granted points somewhere that was not,
/// and a link to a refused place is never followed.
fn check_unchanged(path: &Path) -> Result<(), PreviewError> {
    match guard::walk(path) {
        Some(now) if now == path => Ok(()),
        Some(_) => Err(PreviewError::NotPermitted(
            "the file was moved or replaced since its link was found",
        )),
        None if fs::symlink_metadata(path).is_err() && !guard::is_refused_path(path) => {
            Err(PreviewError::NotFound)
        }
        None => Err(PreviewError::NotPermitted(
            "the file was moved or replaced since its link was found",
        )),
    }
}

/// Fails when the file opened is not the one that was granted: something
/// on the way to it was swapped since.
fn check_identity(granted: Option<FileId>, now: Option<FileId>) -> Result<(), PreviewError> {
    match granted {
        Some(granted) if now != Some(granted) => Err(PreviewError::NotPermitted(
            "the file was replaced since its link was found",
        )),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn open_no_follow(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;

    let flags = rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::NOFOLLOW;
    #[allow(clippy::cast_possible_wrap)]
    let flags = flags.bits() as i32;
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(path)
}

#[cfg(windows)]
fn open_no_follow(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;

    /// `FILE_FLAG_OPEN_REPARSE_POINT`: open a symbolic link itself, which
    /// the check of the handle then refuses, instead of what it points to.
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)
}

/// Reads the preview of `path`, a granted path, within `limits`.
pub(crate) fn read(
    path: &Path,
    display_path: String,
    identity: Option<FileId>,
    limits: Limits,
) -> Result<ReadOutcome, PreviewError> {
    check_unchanged(path)?;
    let metadata = fs::symlink_metadata(path).map_err(PreviewError::from_io)?;
    if metadata.is_dir() {
        check_identity(identity, FileId::of_path(path))?;
        return Ok(ReadOutcome {
            preview: read_dir(path, display_path, &metadata, limits.entries)?,
            image: None,
        });
    }
    let (file, metadata) = open_regular(path, identity)?;
    let size = metadata.len();
    let modified_at = modified_ms(&metadata);
    let mut preview = Preview {
        path: path.to_string_lossy().into_owned(),
        display_path,
        kind: PreviewKind::Binary,
        language: None,
        text: None,
        encoding: None,
        lossy: false,
        truncated: false,
        size_bytes: size,
        image_url: None,
        entries: None,
        modified_at,
        media_type: None,
        dimensions: None,
    };

    let mut head = Vec::with_capacity(BINARY_SNIFF_BYTES);
    let mut reader = file;
    (&mut reader)
        .take(BINARY_SNIFF_BYTES as u64)
        .read_to_end(&mut head)
        .map_err(PreviewError::from_io)?;

    if language::is_image_name(path)
        && let Some(format) = language::image_format(path, &head)
    {
        preview.kind = PreviewKind::Image;
        preview.truncated = size > MAX_IMAGE_BYTES;
        preview.media_type = Some(format.mime());
        preview.dimensions = media::image_dimensions(format, &head);
        if preview.dimensions.is_none() && format == ImageFormat::Jpeg {
            (&mut reader)
                .take(IMAGE_HEADER_BYTES.saturating_sub(head.len() as u64))
                .read_to_end(&mut head)
                .map_err(PreviewError::from_io)?;
            preview.dimensions = media::image_dimensions(format, &head);
        }
        return Ok(ReadOutcome {
            preview,
            image: (size <= MAX_IMAGE_BYTES).then_some(format),
        });
    }

    if let Some(media_type) = media::media_type(path, &head) {
        // Not text: nothing more is read.
        preview.kind = if media_type == media::PDF {
            PreviewKind::Pdf
        } else {
            PreviewKind::Binary
        };
        preview.media_type = Some(media_type);
        preview.truncated = media_type == media::PDF && size > MAX_PDF_BYTES;
        return Ok(ReadOutcome {
            preview,
            image: None,
        });
    }

    let mut bytes = head;
    if bytes.len() as u64 == BINARY_SNIFF_BYTES as u64 {
        (&mut reader)
            .take((limits.text_bytes + 1).saturating_sub(bytes.len() as u64))
            .read_to_end(&mut bytes)
            .map_err(PreviewError::from_io)?;
    }
    let truncated = bytes.len() as u64 > limits.text_bytes;
    bytes.truncate(usize::try_from(limits.text_bytes).unwrap_or(usize::MAX));

    let Some(decoded) = decode(&bytes, truncated) else {
        return Ok(ReadOutcome {
            preview,
            image: None,
        });
    };
    let first_line = decoded.text.lines().next();
    if language::is_markdown(path) {
        preview.kind = PreviewKind::Markdown;
        preview.language = Some("markdown");
    } else if let Some(language) = language::language(path, first_line) {
        preview.kind = PreviewKind::Code;
        preview.language = Some(language);
    } else {
        preview.kind = PreviewKind::Text;
    }
    preview.encoding = Some(decoded.encoding);
    preview.lossy = decoded.lossy;
    preview.truncated = truncated;
    preview.text = Some(decoded.text);
    Ok(ReadOutcome {
        preview,
        image: None,
    })
}

/// Reads an image for the webview: its bytes, if it is still an image the
/// preview shows and not larger than [`MAX_IMAGE_BYTES`].
pub(crate) fn read_image(
    path: &Path,
    identity: Option<FileId>,
) -> Result<(Vec<u8>, ImageFormat), PreviewError> {
    let (file, metadata) = open_regular(path, identity)?;
    if metadata.len() > MAX_IMAGE_BYTES {
        return Err(PreviewError::TooLarge {
            size: metadata.len(),
        });
    }
    let mut bytes = Vec::new();
    file.take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(PreviewError::from_io)?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err(PreviewError::TooLarge {
            size: bytes.len() as u64,
        });
    }
    if !language::is_image_name(path) {
        return Err(PreviewError::NotPermitted("only images are served"));
    }
    let format = language::image_format(path, &bytes)
        .ok_or(PreviewError::NotPermitted("only images are served"))?;
    Ok((bytes, format))
}

/// Reads a PDF document for the webview to draw: its bytes, if it is still
/// a PDF (by its name and its first bytes) and not larger than
/// [`MAX_PDF_BYTES`].
pub(crate) fn read_pdf(path: &Path, identity: Option<FileId>) -> Result<Vec<u8>, PreviewError> {
    let (file, metadata) = open_regular(path, identity)?;
    if !media::is_pdf_name(path) {
        return Err(PreviewError::NotPermitted("only PDF documents are served"));
    }
    if metadata.len() > MAX_PDF_BYTES {
        return Err(PreviewError::TooLarge {
            size: metadata.len(),
        });
    }
    let mut bytes = Vec::new();
    file.take(MAX_PDF_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(PreviewError::from_io)?;
    if bytes.len() as u64 > MAX_PDF_BYTES {
        return Err(PreviewError::TooLarge {
            size: bytes.len() as u64,
        });
    }
    if !media::is_pdf(&bytes) {
        return Err(PreviewError::NotPermitted("only PDF documents are served"));
    }
    Ok(bytes)
}

fn read_dir(
    path: &Path,
    display_path: String,
    metadata: &Metadata,
    limit: usize,
) -> Result<Preview, PreviewError> {
    let mut entries = Vec::new();
    let mut truncated = false;
    for entry in fs::read_dir(path).map_err(PreviewError::from_io)? {
        let Ok(entry) = entry else { continue };
        if entries.len() == MAX_ENTRIES {
            truncated = true;
            break;
        }
        let kind = match entry.file_type() {
            Ok(kind) if kind.is_symlink() => EntryKind::Symlink,
            Ok(kind) if kind.is_dir() => EntryKind::Directory,
            Ok(kind) if kind.is_file() => EntryKind::File,
            _ => EntryKind::Other,
        };
        entries.push(DirEntry {
            name: entry.file_name().to_string_lossy().into_owned(),
            kind,
        });
    }
    entries.sort_by(|a, b| {
        (a.kind != EntryKind::Directory)
            .cmp(&(b.kind != EntryKind::Directory))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    if entries.len() > limit {
        entries.truncate(limit);
        truncated = true;
    }
    Ok(Preview {
        path: path.to_string_lossy().into_owned(),
        display_path,
        kind: PreviewKind::Directory,
        language: None,
        text: None,
        encoding: None,
        lossy: false,
        truncated,
        size_bytes: 0,
        image_url: None,
        entries: Some(entries),
        modified_at: modified_ms(metadata),
        media_type: None,
        dimensions: None,
    })
}

/// When a file last changed, in milliseconds since 1970; 0 when unknown.
pub(crate) fn modified_ms(metadata: &Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Text decoded for the preview.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Decoded {
    pub(crate) text: String,
    pub(crate) encoding: TextEncoding,
    pub(crate) lossy: bool,
}

/// Decodes the bytes of a file as text. `None` when they are binary: a NUL
/// in the first [`BINARY_SNIFF_BYTES`] outside UTF-16 text. `cut` says the
/// bytes stop in the middle of the file, so that a character cut in two at
/// the end is dropped rather than counted as invalid.
pub(crate) fn decode(bytes: &[u8], cut: bool) -> Option<Decoded> {
    if let Some(rest) = bytes.strip_prefix(b"\xff\xfe") {
        return Some(utf16(rest, u16::from_le_bytes, TextEncoding::Utf16le));
    }
    if let Some(rest) = bytes.strip_prefix(b"\xfe\xff") {
        return Some(utf16(rest, u16::from_be_bytes, TextEncoding::Utf16be));
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if bytes[..bytes.len().min(BINARY_SNIFF_BYTES)].contains(&0) {
        return None;
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(Decoded {
            text: text.to_owned(),
            encoding: TextEncoding::Utf8,
            lossy: false,
        }),
        Err(error) if cut && error.error_len().is_none() => {
            // Only the last character is incomplete.
            let valid = &bytes[..error.valid_up_to()];
            Some(Decoded {
                text: String::from_utf8_lossy(valid).into_owned(),
                encoding: TextEncoding::Utf8,
                lossy: false,
            })
        }
        Err(_) => Some(Decoded {
            text: String::from_utf8_lossy(bytes).into_owned(),
            encoding: TextEncoding::Utf8,
            lossy: true,
        }),
    }
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16, encoding: TextEncoding) -> Decoded {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| unit(*pair))
        .collect();
    let mut lossy = false;
    let text: String = char::decode_utf16(units)
        .map(|c| {
            c.unwrap_or_else(|_| {
                lossy = true;
                char::REPLACEMENT_CHARACTER
            })
        })
        .collect();
    Decoded {
        text,
        encoding,
        lossy,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_decoded_from_its_encoding() {
        let utf8 = decode("héllo".as_bytes(), false).unwrap();
        assert_eq!(
            (utf8.text.as_str(), utf8.encoding, utf8.lossy),
            ("héllo", TextEncoding::Utf8, false)
        );
        let bom = decode(b"\xef\xbb\xbfhi", false).unwrap();
        assert_eq!(bom.text, "hi");

        let le: Vec<u8> = [0xff, 0xfe]
            .into_iter()
            .chain("hé".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let le = decode(&le, false).unwrap();
        assert_eq!(
            (le.text.as_str(), le.encoding),
            ("hé", TextEncoding::Utf16le)
        );
        let be: Vec<u8> = [0xfe, 0xff]
            .into_iter()
            .chain("hé".encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        assert_eq!(decode(&be, false).unwrap().encoding, TextEncoding::Utf16be);

        // Latin-1 is not UTF-8: shown with replacements, and said so.
        let latin1 = decode(b"caf\xe9 au lait", false).unwrap();
        assert!(latin1.lossy);
        assert_eq!(latin1.text, "caf\u{fffd} au lait");
    }

    #[test]
    fn a_character_cut_by_the_limit_is_not_an_error() {
        let bytes = "aé".as_bytes();
        let cut = &bytes[..2];
        let decoded = decode(cut, true).unwrap();
        assert_eq!((decoded.text.as_str(), decoded.lossy), ("a", false));
        assert!(decode(cut, false).unwrap().lossy);
    }

    #[test]
    fn binary_data_is_not_text() {
        assert_eq!(decode(b"PK\x03\x04\0\0", false), None);
        let mut late_nul = vec![b'a'; BINARY_SNIFF_BYTES];
        late_nul.push(0);
        assert!(decode(&late_nul, false).is_some());
    }
}
