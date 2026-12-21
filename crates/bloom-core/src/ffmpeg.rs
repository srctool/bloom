// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Finds FFmpeg (setting, PATH, downloaded copy) and the pinned download list (BL-5, FR-17).
//!
//! Plain functions over paths and text: starting a program and downloading go through the host,
//! which is the sidecar's part. Where a program lives is told by the *command* the host's
//! `process.spawn` takes: a bare name (`ffmpeg`, found on `PATH`) or a path relative to the
//! sprout's storage (`bin/ffmpeg`), which the host runs from there.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

/// Where the FFmpeg that is used comes from. Listed in the order they are tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A file in storage named by the `ffmpegPath` setting.
    Setting,
    /// The one on `PATH`.
    System,
    /// The pinned build **Get FFmpeg** put into storage.
    Downloaded,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Setting => "setting",
            Self::System => "system",
            Self::Downloaded => "downloaded",
        }
    }
}

/// The oldest major version Bloom's arguments need (`-readrate`, `-stats_period`).
pub const MIN_MAJOR: u32 = 5;

/// A program's file name on this OS.
pub fn executable(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

/// The folder of a downloaded build, relative to the storage root.
pub const DOWNLOADED: &str = "bin";

/// What `process.spawn` takes to run `name` from `folder` of the storage (always with `/`).
pub fn command_in(folder: &str, name: &str) -> String {
    format!("{folder}/{}", executable(name))
}

/// The file of `name` in `folder` of the storage root.
pub fn file_in(storage: &Path, folder: &str, name: &str) -> PathBuf {
    folder
        .split('/')
        .fold(storage.to_path_buf(), |path, part| path.join(part))
        .join(executable(name))
}

/// Whether `folder` of the storage holds an FFmpeg.
pub fn installed(storage: &Path, folder: &str) -> bool {
    file_in(storage, folder, "ffmpeg").is_file()
}

/// The version `ffmpeg -version` prints on its first line: `ffmpeg version 7.1.1-static …`,
/// `ffmpeg version n6.0 …`, or a git build `ffmpeg version N-117000-gabc123 …` (kept whole).
pub fn parse_version(output: &str) -> Option<String> {
    let line = output.lines().find(|line| !line.trim().is_empty())?;
    let rest = line.trim().strip_prefix("ffmpeg version ")?;
    let token = rest.split_whitespace().next()?;
    // A release build is `7.1.1`, `n7.1.1` or `7.1.1-static`; the part after `-` is the packager's.
    let release = token.trim_start_matches('n');
    let numbers = release.split('-').next().unwrap_or(release);
    if numbers.starts_with(|c: char| c.is_ascii_digit()) {
        Some(numbers.to_owned())
    } else {
        Some(token.to_owned())
    }
}

/// The major version of what [`parse_version`] gave, when it is a release number.
pub fn major(version: &str) -> Option<u32> {
    version.split('.').next()?.parse().ok()
}

/// A release older than Bloom's arguments need. A git build has no number to compare and is
/// let through.
pub fn too_old(version: &str) -> bool {
    major(version).is_some_and(|major| major < MIN_MAJOR)
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("FFmpeg can't be removed: {0}")]
    Remove(io::Error),
    #[error("The download can't be unpacked: {0}")]
    Unpack(String),
    #[error("FFmpeg can't be put in place: {0}")]
    Install(io::Error),
}

/// Deletes every FFmpeg Bloom keeps in its storage, and what a download left half done.
/// Nothing is left behind; what isn't there is not an error.
pub fn remove(storage: &Path) -> Result<(), Error> {
    for folder in [DOWNLOADED, DOWNLOADING] {
        match fs::remove_dir_all(storage.join(folder)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(Error::Remove(error)),
        }
    }
    Ok(())
}

/// Where a download is unpacked before it replaces what was installed.
pub const DOWNLOADING: &str = "downloading";

/// The forms a pinned build may come in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Archive {
    /// The download is the `ffmpeg` program itself (no `ffprobe`).
    Raw,
    Zip,
    TarGz,
    TarXz,
}

/// One pinned build: where it comes from and what it must hash to. Chosen by the author (Q4):
/// only GitHub hosts, LGPL builds with the hardware encoders.
#[derive(Debug, Clone, Copy)]
pub struct Pin {
    /// `macos`, `windows` or `linux` (`std::env::consts::OS`).
    pub os: &'static str,
    /// `aarch64` or `x86_64` (`std::env::consts::ARCH`).
    pub arch: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    pub url: &'static str,
    /// SHA-256 of the downloaded file: 64 lowercase hex digits.
    pub sha256: &'static str,
    pub archive: Archive,
    /// The paths of the two programs inside the archive.
    pub ffmpeg: &'static str,
    pub ffprobe: &'static str,
}

/// The builds Get FFmpeg may download, chosen by the author (Q4): LGPL 9.1 builds, unmodified
/// copies of BtbN's FFmpeg-Builds autobuild that `creer-inc` mirrors in an immutable release with
/// the source and notices. macOS has none: it runs the `ffmpeg` on `PATH`.
pub const PINS: &[Pin] = &[
    Pin {
        os: "windows",
        arch: "x86_64",
        name: "FFmpeg 9.1 LGPL (Windows x64)",
        version: "9.1",
        url: "https://github.com/creer-inc/ffmpeg-macos-lgpl/releases/download/mirror-autobuild-2026-11-30-12-45-r1/ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-9.1.zip",
        sha256: "b6542fbb6d391bab3c52f77210e2403b3804b90241c3099f8497d8f4ca772536",
        archive: Archive::Zip,
        ffmpeg: "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-9.1/bin/ffmpeg.exe",
        ffprobe: "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-9.1/bin/ffprobe.exe",
    },
    Pin {
        os: "linux",
        arch: "x86_64",
        name: "FFmpeg 9.1 LGPL (Linux x64)",
        version: "9.1",
        url: "https://github.com/creer-inc/ffmpeg-macos-lgpl/releases/download/mirror-autobuild-2026-11-30-12-45-r1/ffmpeg-n9.1-7-gb19b76de55-linux64-lgpl-9.1.tar.xz",
        sha256: "bf268ec74d429d326b1aabcce78012d463f383ada0a2d1c438f9343a753cb1d6",
        archive: Archive::TarXz,
        ffmpeg: "ffmpeg-n9.1-7-gb19b76de55-linux64-lgpl-9.1/bin/ffmpeg",
        ffprobe: "ffmpeg-n9.1-7-gb19b76de55-linux64-lgpl-9.1/bin/ffprobe",
    },
];

/// The hosts a pinned address may name: the only network the manifest allows.
pub const HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    // Where github.com's release downloads redirect to.
    "release-assets.githubusercontent.com",
];

/// The pin for this OS and CPU.
pub fn pin_for<'a>(pins: &'a [Pin], os: &str, arch: &str) -> Option<&'a Pin> {
    pins.iter().find(|pin| pin.os == os && pin.arch == arch)
}

/// Whether `text` is a SHA-256 as the list writes it.
pub fn valid_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// What is wrong with a list, one line each: an unknown OS or CPU, an address that isn't https on
/// an allowed host, a checksum that isn't 64 lowercase hex digits, a duplicate OS and CPU, or an
/// empty name, version or path. A list that passes can't make Get ask for anything else.
pub fn check_pins(pins: &[Pin]) -> Vec<String> {
    let mut problems = Vec::new();
    for (at, pin) in pins.iter().enumerate() {
        let name = format!("{} ({} {})", pin.name, pin.os, pin.arch);
        if !["macos", "windows", "linux"].contains(&pin.os) {
            problems.push(format!("{name}: unknown OS {}", pin.os));
        }
        if !["aarch64", "x86_64"].contains(&pin.arch) {
            problems.push(format!("{name}: unknown CPU {}", pin.arch));
        }
        let host = pin
            .url
            .strip_prefix("https://")
            .and_then(|rest| rest.split('/').next());
        if !host.is_some_and(|host| HOSTS.contains(&host)) {
            problems.push(format!("{name}: the address must be https on {HOSTS:?}"));
        }
        if !valid_sha256(pin.sha256) {
            problems.push(format!(
                "{name}: the checksum isn't 64 lowercase hex digits"
            ));
        }
        if pin.name.is_empty() || pin.version.is_empty() || pin.ffmpeg.is_empty() {
            problems.push(format!("{name}: name, version and ffmpeg path are needed"));
        }
        if pins[..at]
            .iter()
            .any(|before| before.os == pin.os && before.arch == pin.arch)
        {
            problems.push(format!("{name}: listed twice"));
        }
    }
    problems
}

/// Takes the programs out of the downloaded `archive` into `into`, as `ffmpeg` and `ffprobe`
/// (with `.exe` on Windows).
pub fn unpack(archive: &Path, pin: &Pin, into: &Path) -> Result<(), Error> {
    let fail = |error: io::Error| Error::Unpack(error.to_string());
    fs::create_dir_all(into).map_err(fail)?;
    match pin.archive {
        Archive::Raw => fs::copy(archive, into.join(executable("ffmpeg")))
            .map(|_| ())
            .map_err(fail),
        Archive::Zip => unzip(archive, pin, into),
        Archive::TarGz => {
            let file = fs::File::open(archive).map_err(fail)?;
            untar(flate2::read::GzDecoder::new(file), pin, into)
        }
        Archive::TarXz => {
            // lzma-rs decodes into a writer, so the tar is made on the side and read from there.
            let tar = into.join("decoded.tar");
            let mut from = io::BufReader::new(fs::File::open(archive).map_err(fail)?);
            let mut out = fs::File::create(&tar).map_err(fail)?;
            lzma_rs::xz_decompress(&mut from, &mut out)
                .map_err(|error| Error::Unpack(error.to_string()))?;
            drop(out);
            let result = untar(fs::File::open(&tar).map_err(fail)?, pin, into);
            let _ = fs::remove_file(&tar);
            result
        }
    }
}

/// Names `entry` the way the pin does: without a leading `./`.
fn same_entry(entry: &str, wanted: &str) -> bool {
    entry.trim_start_matches("./") == wanted.trim_start_matches("./")
}

/// The programs to take out: the pin's paths and what they are called in storage. `ffprobe` is
/// optional in a pin.
fn wanted(pin: &Pin) -> Vec<(&'static str, String)> {
    let mut list = vec![(pin.ffmpeg, executable("ffmpeg"))];
    if !pin.ffprobe.is_empty() {
        list.push((pin.ffprobe, executable("ffprobe")));
    }
    list
}

fn unzip(archive: &Path, pin: &Pin, into: &Path) -> Result<(), Error> {
    let fail = |error: &dyn std::fmt::Display| Error::Unpack(error.to_string());
    let mut zip = zip::ZipArchive::new(fs::File::open(archive).map_err(|e| fail(&e))?)
        .map_err(|e| fail(&e))?;
    for (path, name) in wanted(pin) {
        // Looked up by name, never extracted by it: no entry decides where a file goes.
        let found = (0..zip.len()).find(|&at| {
            zip.by_index_raw(at)
                .is_ok_and(|entry| same_entry(entry.name(), path))
        });
        let at = found.ok_or_else(|| Error::Unpack(format!("the archive has no {path}")))?;
        let mut entry = zip.by_index(at).map_err(|e| fail(&e))?;
        let mut out = fs::File::create(into.join(name)).map_err(|e| fail(&e))?;
        io::copy(&mut entry, &mut out).map_err(|e| fail(&e))?;
    }
    Ok(())
}

fn untar(reader: impl io::Read, pin: &Pin, into: &Path) -> Result<(), Error> {
    let fail = |error: &dyn std::fmt::Display| Error::Unpack(error.to_string());
    let list = wanted(pin);
    let mut found = vec![false; list.len()];
    let mut tar = tar::Archive::new(reader);
    for entry in tar.entries().map_err(|e| fail(&e))? {
        let mut entry = entry.map_err(|e| fail(&e))?;
        let path = entry
            .path()
            .map_err(|e| fail(&e))?
            .to_string_lossy()
            .into_owned();
        if let Some(at) = list
            .iter()
            .position(|(wanted, _)| same_entry(&path, wanted))
        {
            let mut out = fs::File::create(into.join(&list[at].1)).map_err(|e| fail(&e))?;
            io::copy(&mut entry, &mut out).map_err(|e| fail(&e))?;
            found[at] = true;
        }
    }
    match list.iter().zip(&found).find(|(_, found)| !**found) {
        Some(((path, _), _)) => Err(Error::Unpack(format!("the archive has no {path}"))),
        None => Ok(()),
    }
}

/// Puts the unpacked programs into `bin` of the storage, replacing what was there from an earlier
/// download, and makes them runnable.
pub fn install(storage: &Path, unpacked: &Path) -> Result<(), Error> {
    let bin = storage.join(DOWNLOADED);
    fs::create_dir_all(&bin).map_err(Error::Install)?;
    for name in ["ffmpeg", "ffprobe"] {
        let from = unpacked.join(executable(name));
        let to = bin.join(executable(name));
        match fs::remove_file(&to) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(Error::Install(error)),
        }
        if from.is_file() {
            fs::rename(&from, &to).map_err(Error::Install)?;
            make_runnable(&to).map_err(Error::Install)?;
        }
    }
    if !installed(storage, DOWNLOADED) {
        return Err(Error::Install(io::Error::other("the build has no ffmpeg")));
    }
    Ok(())
}

#[cfg(unix)]
fn make_runnable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_runnable(_: &Path) -> io::Result<()> {
    Ok(())
}
