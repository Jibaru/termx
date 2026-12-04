//! What a file that is not text holds, from its first bytes: a PDF, a
//! video, a song, an archive; and the size of an image, from its header.
//!
//! Only headers are looked at, never decoded: the size of an image is read
//! before the webview is given it, so that the hover card can refuse to
//! load one that would take hundreds of megabytes once decoded.

use std::path::Path;

use serde::Serialize;

use super::language::ImageFormat;

/// The media type of a PDF document.
pub const PDF: &str = "application/pdf";

/// How far into a file `%PDF-` is looked for: the standard lets a few bytes
/// of something else come first, and readers accept up to 1024.
const PDF_MAGIC_WITHIN: usize = 1024;

/// The width and height of an image, in pixels, as its header says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dimensions {
    /// In pixels.
    pub width: u32,
    /// In pixels.
    pub height: u32,
}

impl Dimensions {
    /// How many pixels the image has once decoded.
    #[must_use]
    pub fn pixels(self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

/// Whether the name of `path` says it is a PDF document.
#[must_use]
pub fn is_pdf_name(path: &Path) -> bool {
    extension(path).as_deref() == Some("pdf")
}

/// Whether `head`, the start of a file, is a PDF document: `%PDF-` within
/// its first 1024 bytes.
#[must_use]
pub fn is_pdf(head: &[u8]) -> bool {
    let window = &head[..head.len().min(PDF_MAGIC_WITHIN)];
    window.windows(5).any(|bytes| bytes == b"%PDF-")
}

/// The media type of a file that is not text, from its first bytes (and its
/// name, where the bytes say less than the name: Matroska or WebM).
/// `None` when it is none the preview has words for.
#[must_use]
pub fn media_type(path: &Path, head: &[u8]) -> Option<&'static str> {
    let starts = |magic: &[u8]| head.starts_with(magic);
    let ext = extension(path);
    if is_pdf(head) && is_pdf_name(path) {
        return Some(PDF);
    }
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        let brand = &head[8..12];
        return Some(match brand {
            b"qt  " => "video/quicktime",
            b"M4A " | b"M4B " | b"M4P " => "audio/mp4",
            b"avif" | b"avis" => "image/avif",
            b"heic" | b"heix" | b"mif1" | b"msf1" => "image/heic",
            _ if ext.as_deref() == Some("m4a") => "audio/mp4",
            _ => "video/mp4",
        });
    }
    if starts(b"\x1a\x45\xdf\xa3") {
        return Some(match ext.as_deref() {
            Some("webm") => "video/webm",
            Some("mka") => "audio/x-matroska",
            _ => "video/x-matroska",
        });
    }
    // An ID3 tag, or the sync word of an MPEG audio frame in a file named
    // so: `ff fe` alone is also the byte order mark of UTF-16 text.
    let sync = head.len() >= 2 && head[0] == 0xff && head[1] & 0xe0 == 0xe0;
    if starts(b"ID3") || (sync && matches!(ext.as_deref(), Some("mp3" | "mp2" | "mpga" | "aac"))) {
        if ext.as_deref() == Some("aac") {
            return Some("audio/aac");
        }
        return Some("audio/mpeg");
    }
    if head.len() >= 12 && starts(b"RIFF") {
        return match &head[8..12] {
            b"WAVE" => Some("audio/wav"),
            b"AVI " => Some("video/x-msvideo"),
            b"WEBP" => Some("image/webp"),
            _ => None,
        };
    }
    if starts(b"OggS") {
        return Some(if ext.as_deref() == Some("ogv") {
            "video/ogg"
        } else {
            "audio/ogg"
        });
    }
    if starts(b"fLaC") {
        return Some("audio/flac");
    }
    if starts(b"PK\x03\x04") || starts(b"PK\x05\x06") {
        return Some("application/zip");
    }
    if starts(b"\x1f\x8b") {
        return Some("application/gzip");
    }
    if starts(b"\x28\xb5\x2f\xfd") {
        return Some("application/zstd");
    }
    if starts(b"7z\xbc\xaf\x27\x1c") {
        return Some("application/x-7z-compressed");
    }
    if starts(b"\0asm") {
        return Some("application/wasm");
    }
    if starts(b"SQLite format 3\0") {
        return Some("application/vnd.sqlite3");
    }
    if head.len() >= 262 && &head[257..262] == b"ustar" {
        return Some("application/x-tar");
    }
    None
}

/// The size of an image from its header, when its format says it early:
/// PNG, GIF, JPEG, WebP, BMP and icons. `None` for SVG and AVIF, and when
/// the header is not in `head`.
#[must_use]
pub fn image_dimensions(format: ImageFormat, head: &[u8]) -> Option<Dimensions> {
    let dimensions = match format {
        ImageFormat::Png => png(head),
        ImageFormat::Gif => gif(head),
        ImageFormat::Jpeg => jpeg(head),
        ImageFormat::Webp => webp(head),
        ImageFormat::Bmp => bmp(head),
        ImageFormat::Ico => ico(head),
        ImageFormat::Avif | ImageFormat::Svg => None,
    }?;
    (dimensions.width > 0 && dimensions.height > 0).then_some(dimensions)
}

fn be16(bytes: &[u8], at: usize) -> Option<u32> {
    let pair = bytes.get(at..at + 2)?;
    Some(u32::from(u16::from_be_bytes([pair[0], pair[1]])))
}

fn le16(bytes: &[u8], at: usize) -> Option<u32> {
    let pair = bytes.get(at..at + 2)?;
    Some(u32::from(u16::from_le_bytes([pair[0], pair[1]])))
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let quad = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes([quad[0], quad[1], quad[2], quad[3]]))
}

fn le24(bytes: &[u8], at: usize) -> Option<u32> {
    let three = bytes.get(at..at + 3)?;
    Some(u32::from(three[0]) | (u32::from(three[1]) << 8) | (u32::from(three[2]) << 16))
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    let quad = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes([quad[0], quad[1], quad[2], quad[3]]))
}

fn png(head: &[u8]) -> Option<Dimensions> {
    // The signature, then the length and the type of IHDR, which comes first.
    if head.get(12..16)? != b"IHDR" {
        return None;
    }
    Some(Dimensions {
        width: be32(head, 16)?,
        height: be32(head, 20)?,
    })
}

fn gif(head: &[u8]) -> Option<Dimensions> {
    Some(Dimensions {
        width: le16(head, 6)?,
        height: le16(head, 8)?,
    })
}

/// Walks the markers of a JPEG to its first frame header (SOF0 to SOF15,
/// but DHT, JPG and DAC).
fn jpeg(head: &[u8]) -> Option<Dimensions> {
    let mut at = 2;
    loop {
        // Markers may be padded with any number of 0xff.
        while *head.get(at)? == 0xff && *head.get(at + 1)? == 0xff {
            at += 1;
        }
        if *head.get(at)? != 0xff {
            return None;
        }
        let marker = *head.get(at + 1)?;
        match marker {
            // Markers without a length.
            0x01 | 0xd0..=0xd7 => {
                at += 2;
                continue;
            }
            // The start of the scan, or the end of the image: no frame.
            0xd9 | 0xda => return None,
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => {
                return Some(Dimensions {
                    height: be16(head, at + 5)?,
                    width: be16(head, at + 7)?,
                });
            }
            _ => {}
        }
        let length = usize::try_from(be16(head, at + 2)?).ok()?;
        if length < 2 {
            return None;
        }
        at += 2 + length;
    }
}

fn webp(head: &[u8]) -> Option<Dimensions> {
    match head.get(12..16)? {
        b"VP8 " => {
            // A key frame: its start code, then 14 bits of each size.
            if head.get(23..26)? != b"\x9d\x01\x2a" {
                return None;
            }
            Some(Dimensions {
                width: le16(head, 26)? & 0x3fff,
                height: le16(head, 28)? & 0x3fff,
            })
        }
        b"VP8L" => {
            if *head.get(20)? != 0x2f {
                return None;
            }
            let bits = le32(head, 21)?;
            Some(Dimensions {
                width: (bits & 0x3fff) + 1,
                height: ((bits >> 14) & 0x3fff) + 1,
            })
        }
        b"VP8X" => Some(Dimensions {
            width: le24(head, 24)? + 1,
            height: le24(head, 27)? + 1,
        }),
        _ => None,
    }
}

fn bmp(head: &[u8]) -> Option<Dimensions> {
    let header = le32(head, 14)?;
    if header == 12 {
        // The header of OS/2: sizes on 16 bits.
        return Some(Dimensions {
            width: le16(head, 18)?,
            height: le16(head, 20)?,
        });
    }
    let width = i32::from_le_bytes(head.get(18..22)?.try_into().ok()?);
    // A negative height is an image stored top to bottom.
    let height = i32::from_le_bytes(head.get(22..26)?.try_into().ok()?);
    Some(Dimensions {
        width: width.unsigned_abs(),
        height: height.unsigned_abs(),
    })
}

fn ico(head: &[u8]) -> Option<Dimensions> {
    // The first image of the directory; 0 stands for 256.
    let size = |byte: u8| if byte == 0 { 256 } else { u32::from(byte) };
    Some(Dimensions {
        width: size(*head.get(6)?),
        height: size(*head.get(7)?),
    })
}

/// The extension of `path`, in lower case.
fn extension(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dims(width: u32, height: u32) -> Option<Dimensions> {
        Some(Dimensions { width, height })
    }

    #[test]
    fn pdfs_are_told_by_their_bytes_and_name() {
        assert!(is_pdf(b"%PDF-1.7\n"));
        assert!(is_pdf(b"\xef\xbb\xbf  %PDF-1.4"));
        assert!(!is_pdf(b"% PDF-1.4"));
        let mut late = vec![b' '; PDF_MAGIC_WITHIN];
        late.extend_from_slice(b"%PDF-1.4");
        assert!(!is_pdf(&late), "past the first 1024 bytes");
        assert!(is_pdf_name(Path::new("a/Report.PDF")));
        assert!(!is_pdf_name(Path::new("a/report.pdf.txt")));
        assert_eq!(media_type(Path::new("x.pdf"), b"%PDF-1.7"), Some(PDF));
        // A PDF must be named so to be one: the name is what the user saw.
        assert_eq!(media_type(Path::new("x.bin"), b"%PDF-1.7"), None);
    }

    #[test]
    fn media_types_from_the_first_bytes() {
        let table: [(&str, &[u8], Option<&str>); 14] = [
            ("a.mp4", b"\0\0\0\x18ftypisom\0\0\x02\0", Some("video/mp4")),
            (
                "a.mov",
                b"\0\0\0\x14ftypqt  \0\0\x02\0",
                Some("video/quicktime"),
            ),
            ("a.m4a", b"\0\0\0\x20ftypM4A \0\0\0\0", Some("audio/mp4")),
            (
                "a.webm",
                b"\x1a\x45\xdf\xa3\x9f\x42\x86",
                Some("video/webm"),
            ),
            (
                "a.mkv",
                b"\x1a\x45\xdf\xa3\x9f\x42\x86",
                Some("video/x-matroska"),
            ),
            ("a.mp3", b"ID3\x04\0\0\0\0\0\0", Some("audio/mpeg")),
            ("a.mp3", b"\xff\xfb\x90\x44", Some("audio/mpeg")),
            ("a.wav", b"RIFF\0\0\0\0WAVEfmt ", Some("audio/wav")),
            ("a.ogg", b"OggS\0\x02", Some("audio/ogg")),
            ("a.flac", b"fLaC\0\0\0\x22", Some("audio/flac")),
            ("a.zip", b"PK\x03\x04\x14\0", Some("application/zip")),
            ("a.gz", b"\x1f\x8b\x08\0", Some("application/gzip")),
            (
                "a.db",
                b"SQLite format 3\0",
                Some("application/vnd.sqlite3"),
            ),
            ("a.bin", b"\0\x01\x02\x03", None),
        ];
        // The byte order mark of UTF-16 text is no MPEG frame.
        assert_eq!(media_type(Path::new("a.txt"), b"\xff\xfeh\0i\0"), None);
        for (name, head, expected) in table {
            assert_eq!(media_type(Path::new(name), head), expected, "{name}");
        }
    }

    #[test]
    fn sizes_of_images_from_their_headers() {
        let png_head = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x01\x40\0\0\0\xf0\x08\x06";
        assert_eq!(image_dimensions(ImageFormat::Png, png_head), dims(320, 240));
        assert_eq!(
            image_dimensions(ImageFormat::Png, b"\x89PNG\r\n\x1a\n"),
            None,
            "cut before the header"
        );

        assert_eq!(
            image_dimensions(ImageFormat::Gif, b"GIF89a\x40\x01\xf0\0"),
            dims(320, 240)
        );

        // SOI, an APP0 of 16 bytes, then SOF0 with 240 rows of 320.
        let mut jpeg_head = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10];
        jpeg_head.extend_from_slice(&[0; 14]);
        jpeg_head.extend_from_slice(&[0xff, 0xc0, 0x00, 0x11, 0x08, 0x00, 0xf0, 0x01, 0x40]);
        assert_eq!(
            image_dimensions(ImageFormat::Jpeg, &jpeg_head),
            dims(320, 240)
        );
        // A Huffman table (DHT, 0xc4) is no frame.
        let mut dht = vec![0xff, 0xd8, 0xff, 0xc4, 0x00, 0x04, 0, 0];
        dht.extend_from_slice(&[0xff, 0xc2, 0x00, 0x11, 0x08, 0x00, 0x10, 0x00, 0x20]);
        assert_eq!(image_dimensions(ImageFormat::Jpeg, &dht), dims(32, 16));
        assert_eq!(
            image_dimensions(ImageFormat::Jpeg, &[0xff, 0xd8, 0xff, 0xda, 0, 2]),
            None
        );
        assert_eq!(
            image_dimensions(ImageFormat::Jpeg, &[0xff, 0xd8, 0xff, 0xe1, 0xff, 0xff]),
            None,
            "a segment longer than what was read"
        );

        let mut vp8x = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
        vp8x.extend_from_slice(&[0x3f, 0x01, 0x00, 0xef, 0x00, 0x00]);
        assert_eq!(image_dimensions(ImageFormat::Webp, &vp8x), dims(320, 240));
        let mut vp8l = b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f".to_vec();
        let bits: u32 = 319 | (239 << 14);
        vp8l.extend_from_slice(&bits.to_le_bytes());
        assert_eq!(image_dimensions(ImageFormat::Webp, &vp8l), dims(320, 240));

        let mut bmp_head = b"BM".to_vec();
        bmp_head.extend_from_slice(&[0; 12]);
        bmp_head.extend_from_slice(&40u32.to_le_bytes());
        bmp_head.extend_from_slice(&320i32.to_le_bytes());
        bmp_head.extend_from_slice(&(-240i32).to_le_bytes());
        assert_eq!(
            image_dimensions(ImageFormat::Bmp, &bmp_head),
            dims(320, 240)
        );

        assert_eq!(
            image_dimensions(ImageFormat::Ico, b"\0\0\x01\0\x01\0\0\x20"),
            dims(256, 32)
        );
        assert_eq!(image_dimensions(ImageFormat::Svg, b"<svg/>"), None);
        assert_eq!(
            image_dimensions(ImageFormat::Gif, b"GIF89a\0\0\0\0"),
            None,
            "an image of no pixels"
        );
        assert_eq!(dims(320, 240).unwrap().pixels(), 76_800);
    }
}
