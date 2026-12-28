// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Media detection (FR-1): by extension first, by magic bytes only when the extension can't say.
//!
//! Reading the header of every file would make walking 100k files slow (NFR-1), so a known media
//! extension is trusted and a known non-media one is skipped without opening the file. Only files
//! with no extension, an unknown one, or an ambiguous one (`.ts`, `.hdr`) are sniffed.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// What kind of media a file is. Matches `kind` in the protocol's `bloom.items`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MediaKind {
    Image,
    Video,
    Audio,
}

/// What the extension alone says about a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByExtension {
    Media(MediaKind),
    NotMedia,
    /// No extension, an unknown one, or one shared by media and non-media files: sniff.
    Sniff,
}

/// How many header bytes [`sniff`] looks at. Two MPEG-TS packets (2 × 188) need the most.
pub const SNIFF_LEN: usize = 512;

/// Every format in the manifest's openers and the Overview's scope (FR-1, FR-18, FR-20).
/// Showing the M2 formats is later work; recognising them now keeps the walk stable.
const IMAGE: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "apng", "gif", "webp", "avif", "bmp", "dib", "ico", "cur",
    "svg", "tif", "tiff", "heic", "heif", "hif", "jxl", "psd", "psb", "exr", "tga",
    // RAW
    "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "dng", "pef",
    "srw", "x3f", "3fr", "erf", "kdc", "mrw", "iiq",
];
const VIDEO: &[&str] = &[
    "mp4", "m4v", "mov", "qt", "mkv", "webm", "avi", "wmv", "asf", "flv", "f4v", "mpg", "mpeg",
    "mpe", "m2v", "m2ts", "mts", "3gp", "3g2", "ogv", "vob", "mxf", "rm", "rmvb", "divx", "dv",
];
const AUDIO: &[&str] = &[
    "mp3", "m4a", "m4b", "aac", "flac", "ogg", "oga", "opus", "wav", "wave", "aif", "aiff", "aifc",
    "wma", "ape", "wv", "mka", "ac3", "eac3", "dts", "amr", "caf", "au",
];
/// `.ts` is TypeScript or MPEG-TS; `.hdr` is Radiance HDR or an ENVI header.
const AMBIGUOUS: &[&str] = &["ts", "hdr"];
/// Common non-media files in a project, skipped without reading. Anything not listed is sniffed.
const NOT_MEDIA: &[&str] = &[
    "txt", "md", "markdown", "rst", "adoc", "rtf", "pdf", "doc", "docx", "odt", "xls", "xlsx",
    "ods", "ppt", "pptx", "odp", "csv", "tsv", "json", "jsonc", "json5", "toml", "yaml", "yml",
    "xml", "ini", "cfg", "conf", "env", "lock", "log", "rs", "tsx", "js", "mjs", "cjs", "jsx",
    "css", "scss", "sass", "less", "html", "htm", "vue", "svelte", "astro", "py", "pyi", "rb",
    "go", "java", "kt", "kts", "scala", "swift", "m", "mm", "c", "h", "cc", "cpp", "cxx", "hpp",
    "hh", "cs", "fs", "php", "pl", "lua", "r", "dart", "ex", "exs", "erl", "hs", "ml", "zig",
    "nim", "sh", "bash", "zsh", "fish", "ps1", "bat", "cmd", "sql", "graphql", "proto", "gradle",
    "map", "wasm", "zip", "tar", "gz", "tgz", "bz2", "xz", "zst", "7z", "rar", "dmg", "pkg", "deb",
    "rpm", "msi", "exe", "dll", "so", "dylib", "a", "o", "obj", "lib", "class", "jar", "pyc",
    "iso", "img", "ttf", "otf", "woff", "woff2", "sqlite", "db", "patch", "diff",
];

/// Classifies a file name by its extension, ignoring case.
pub fn by_extension(name: &str) -> ByExtension {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return ByExtension::Sniff;
    };
    // A dotfile like `.gitignore` has no extension, just a name.
    if stem.is_empty() {
        return ByExtension::Sniff;
    }
    let ext = ext.to_ascii_lowercase();
    let is = |list: &[&str]| list.contains(&ext.as_str());
    if is(AMBIGUOUS) {
        ByExtension::Sniff
    } else if is(IMAGE) {
        ByExtension::Media(MediaKind::Image)
    } else if is(VIDEO) {
        ByExtension::Media(MediaKind::Video)
    } else if is(AUDIO) {
        ByExtension::Media(MediaKind::Audio)
    } else if is(NOT_MEDIA) {
        ByExtension::NotMedia
    } else {
        ByExtension::Sniff
    }
}

/// Recognises media from the first bytes of a file ([`SNIFF_LEN`] are enough).
pub fn sniff(h: &[u8]) -> Option<MediaKind> {
    use MediaKind::{Audio, Image, Video};
    let at = |offset: usize, magic: &[u8]| h.get(offset..offset + magic.len()) == Some(magic);

    // ISO base media (MP4, MOV, 3GP, HEIF, AVIF, CR3): the `ftyp` box's major brand decides.
    if at(4, b"ftyp") {
        let brand = h.get(8..12)?;
        return Some(match brand {
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1"
            | b"avif" | b"avis" | b"crx " => Image,
            b"M4A " | b"M4B " | b"M4P " | b"F4A " | b"F4B " => Audio,
            _ => Video,
        });
    }
    // RIFF: WebP, AVI, WAV.
    if at(0, b"RIFF") {
        return match h.get(8..12)? {
            b"WEBP" => Some(Image),
            b"AVI " => Some(Video),
            b"WAVE" => Some(Audio),
            _ => None,
        };
    }
    // Ogg: the first packet names the codec.
    if at(0, b"OggS") {
        return Some(if at(28, b"\x80theora") { Video } else { Audio });
    }
    // Two MPEG-TS packets: a single 0x47 would match too much.
    if h.len() > 188 && h[0] == 0x47 && h[188] == 0x47 {
        return Some(Video);
    }

    const TABLE: &[(usize, &[u8], MediaKind)] = &[
        // Images
        (0, b"\xff\xd8\xff", Image),             // JPEG
        (0, b"\x89PNG\r\n\x1a\n", Image),        // PNG, APNG
        (0, b"GIF87a", Image),                   // GIF
        (0, b"GIF89a", Image),                   //
        (0, b"II*\0", Image),                    // TIFF, and most RAW: CR2, NEF, ARW, DNG, PEF
        (0, b"MM\0*", Image),                    //
        (0, b"IIRO", Image),                     // Olympus ORF
        (0, b"IIRS", Image),                     //
        (0, b"IIU\0", Image),                    // Panasonic RW2
        (0, b"FUJIFILMCCD-RAW", Image),          // Fujifilm RAF
        (0, b"8BPS", Image),                     // PSD, PSB
        (0, b"\xff\x0a", Image),                 // JPEG XL codestream
        (0, b"\0\0\0\x0cJXL \r\n\x87\n", Image), // JPEG XL container
        (0, b"v/1\x01", Image),                  // OpenEXR
        (0, b"#?RADIANCE", Image),               // Radiance HDR
        (0, b"#?RGBE", Image),                   //
        // Video
        (0, b"\x1a\x45\xdf\xa3", Video), // Matroska, WebM (`.mka` is caught by extension)
        (0, b"\x30\x26\xb2\x75\x8e\x66\xcf\x11", Video), // ASF: WMV (`.wma` by extension)
        (0, b"FLV\x01", Video),          // Flash video
        (0, b"\0\0\x01\xba", Video),     // MPEG program stream
        (0, b"\0\0\x01\xb3", Video),     // MPEG video
        (0, b".RMF", Video),             // RealMedia
        // Audio
        (0, b"fLaC", Audio),     // FLAC
        (0, b"ID3", Audio),      // MP3 with an ID3 tag
        (0, b"\xff\xfb", Audio), // MPEG audio frames (MP3)
        (0, b"\xff\xf3", Audio), //
        (0, b"\xff\xf2", Audio), //
        (0, b"\xff\xf1", Audio), // AAC (ADTS)
        (0, b"\xff\xf9", Audio), //
        (0, b"MAC ", Audio),     // Monkey's Audio
        (0, b"wvpk", Audio),     // WavPack
        (0, b"caff", Audio),     // Core Audio
        (0, b".snd", Audio),     // Sun AU
        (0, b"#!AMR", Audio),    // AMR
        (8, b"AIFF", Audio),     // AIFF (after `FORM` and a length)
        (8, b"AIFC", Audio),     //
    ];
    if let Some((_, _, kind)) = TABLE.iter().find(|(offset, magic, _)| at(*offset, magic)) {
        return Some(*kind);
    }
    // BMP and ICO have short signatures; check a reserved field too so text rarely matches.
    if at(0, b"BM") && h.len() >= 14 && h[6..10] == [0, 0, 0, 0] {
        return Some(Image);
    }
    if at(0, b"\0\0\x01\0") && h.len() >= 6 && h[4] > 0 && h[5] == 0 {
        return Some(Image);
    }
    None
}

/// Detects a file's kind: the extension when it decides, the header otherwise.
pub fn detect(path: &Path) -> io::Result<Option<MediaKind>> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    match by_extension(&name) {
        ByExtension::Media(kind) => Ok(Some(kind)),
        ByExtension::NotMedia => Ok(None),
        ByExtension::Sniff => {
            let mut header = Vec::with_capacity(SNIFF_LEN);
            File::open(path)?
                .take(SNIFF_LEN as u64)
                .read_to_end(&mut header)?;
            Ok(sniff(&header))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MediaKind::{Audio, Image, Video};

    /// Croft reads only an opener's `patterns`, globs on the file name (FR-43, its
    /// `resources.rs`); any other key passes `sprout validate` and matches nothing.
    #[test]
    fn fr_1_the_opener_claims_every_media_extension() {
        let manifest = include_str!("../../../../sprout.toml");
        let opener = manifest
            .split("[[contributes.openers]]")
            .nth(1)
            .and_then(|rest| rest.split("\n[").next())
            .unwrap();
        let claimed: Vec<&str> = opener
            .lines()
            .skip_while(|line| !line.starts_with("patterns = ["))
            .take_while(|line| !line.is_empty())
            .flat_map(|line| line.split('"').skip(1).step_by(2))
            .collect();
        // `.ts` is left out: it is TypeScript far more often than MPEG-TS.
        let mut expected: Vec<String> = [IMAGE, VIDEO, AUDIO, &["hdr"]]
            .concat()
            .iter()
            .map(|ext| format!("*.{ext}"))
            .collect();
        expected.sort_unstable();
        let mut claimed: Vec<String> = claimed.iter().map(|p| (*p).to_owned()).collect();
        claimed.sort_unstable();
        assert_eq!(claimed, expected);
    }

    #[test]
    fn fr1_kind_by_extension() {
        let table: &[(&str, ByExtension)] = &[
            ("photo.jpg", ByExtension::Media(Image)),
            ("PHOTO.JPEG", ByExtension::Media(Image)),
            ("shot.Png", ByExtension::Media(Image)),
            ("anim.webp", ByExtension::Media(Image)),
            ("icon.svg", ByExtension::Media(Image)),
            ("IMG_0001.HEIC", ByExtension::Media(Image)),
            ("raw.CR3", ByExtension::Media(Image)),
            ("raw.nef", ByExtension::Media(Image)),
            ("layers.psd", ByExtension::Media(Image)),
            ("next.jxl", ByExtension::Media(Image)),
            ("render.exr", ByExtension::Media(Image)),
            ("clip.mp4", ByExtension::Media(Video)),
            ("clip.MOV", ByExtension::Media(Video)),
            ("film.mkv", ByExtension::Media(Video)),
            ("old.avi", ByExtension::Media(Video)),
            ("screen.webm", ByExtension::Media(Video)),
            ("song.mp3", ByExtension::Media(Audio)),
            ("song.flac", ByExtension::Media(Audio)),
            ("voice.opus", ByExtension::Media(Audio)),
            ("track.wma", ByExtension::Media(Audio)),
            ("a.b.c.png", ByExtension::Media(Image)),
            ("notes.txt", ByExtension::NotMedia),
            ("main.rs", ByExtension::NotMedia),
            ("Cargo.lock", ByExtension::NotMedia),
            ("app.tsx", ByExtension::NotMedia),
            // Ambiguous: TypeScript or MPEG-TS, Radiance or ENVI.
            ("index.ts", ByExtension::Sniff),
            ("sky.hdr", ByExtension::Sniff),
            // No extension, a dotfile, or an unknown one.
            ("README", ByExtension::Sniff),
            (".gitignore", ByExtension::Sniff),
            ("picture.", ByExtension::Sniff),
            ("data.xyz", ByExtension::Sniff),
        ];
        for (name, want) in table {
            assert_eq!(by_extension(name), *want, "{name}");
        }
    }

    fn ftyp(brand: &[u8; 4]) -> Vec<u8> {
        let mut h = b"\0\0\0\x18ftyp".to_vec();
        h.extend_from_slice(brand);
        h
    }

    fn padded(prefix: &[u8], len: usize) -> Vec<u8> {
        let mut h = prefix.to_vec();
        h.resize(len, 0);
        h
    }

    #[test]
    fn fr1_kind_by_header() {
        let mut ogg_theora = padded(b"OggS", 28);
        ogg_theora.extend_from_slice(b"\x80theora");
        let mut ts = vec![0u8; 376];
        ts[0] = 0x47;
        ts[188] = 0x47;
        let mut bmp = padded(b"BM", 14);
        bmp[2] = 0x36;

        let table: Vec<(&str, Vec<u8>, Option<MediaKind>)> = vec![
            ("jpeg", b"\xff\xd8\xff\xe0".to_vec(), Some(Image)),
            ("png", b"\x89PNG\r\n\x1a\n".to_vec(), Some(Image)),
            ("gif", b"GIF89a".to_vec(), Some(Image)),
            ("webp", b"RIFF\0\0\0\0WEBPVP8 ".to_vec(), Some(Image)),
            ("tiff le", b"II*\0".to_vec(), Some(Image)),
            ("tiff be", b"MM\0*".to_vec(), Some(Image)),
            ("psd", b"8BPS".to_vec(), Some(Image)),
            ("heic", ftyp(b"heic"), Some(Image)),
            ("avif", ftyp(b"avif"), Some(Image)),
            ("cr3", ftyp(b"crx "), Some(Image)),
            ("jxl", b"\xff\x0a".to_vec(), Some(Image)),
            ("exr", b"v/1\x01".to_vec(), Some(Image)),
            ("radiance", b"#?RADIANCE\n".to_vec(), Some(Image)),
            ("bmp", bmp, Some(Image)),
            ("ico", b"\0\0\x01\0\x01\0".to_vec(), Some(Image)),
            ("mp4", ftyp(b"isom"), Some(Video)),
            ("mov", ftyp(b"qt  "), Some(Video)),
            ("3gp", ftyp(b"3gp5"), Some(Video)),
            ("m4a", ftyp(b"M4A "), Some(Audio)),
            ("mkv", b"\x1a\x45\xdf\xa3".to_vec(), Some(Video)),
            ("avi", b"RIFF\0\0\0\0AVI LIST".to_vec(), Some(Video)),
            (
                "asf",
                b"\x30\x26\xb2\x75\x8e\x66\xcf\x11".to_vec(),
                Some(Video),
            ),
            ("mpeg-ps", b"\0\0\x01\xba".to_vec(), Some(Video)),
            ("mpeg-ts", ts, Some(Video)),
            ("ogg theora", ogg_theora, Some(Video)),
            ("ogg vorbis", padded(b"OggS", 40), Some(Audio)),
            ("wav", b"RIFF\0\0\0\0WAVEfmt ".to_vec(), Some(Audio)),
            ("flac", b"fLaC".to_vec(), Some(Audio)),
            ("mp3 id3", b"ID3\x04".to_vec(), Some(Audio)),
            ("mp3 frame", b"\xff\xfb\x90".to_vec(), Some(Audio)),
            ("aiff", b"FORM\0\0\0\0AIFF".to_vec(), Some(Audio)),
            // Not media
            ("empty", vec![], None),
            ("text", b"export const x = 1;\n".to_vec(), None),
            ("markdown", b"# Title\n".to_vec(), None),
            (
                "text starting BM",
                b"BMW owners' notes, 2026\n".to_vec(),
                None,
            ),
            ("lone ts sync byte", b"G is for gallery".to_vec(), None),
            ("zip", b"PK\x03\x04".to_vec(), None),
            ("riff other", b"RIFF\0\0\0\0CDXA".to_vec(), None),
            ("short ftyp", b"\0\0\0\x18ftyp".to_vec(), None),
        ];
        for (name, header, want) in table {
            assert_eq!(sniff(&header), want, "{name}");
        }
    }
}
