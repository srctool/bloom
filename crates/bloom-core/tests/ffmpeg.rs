// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! FR-17: finding FFmpeg, its version, and the pinned list's format.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;

use bloom_core::ffmpeg::{
    self, Archive, DOWNLOADED, Pin, check_pins, command_in, file_in, pin_for, too_old,
};

#[test]
fn fr17_version_parsing() {
    let cases = [
        (
            "ffmpeg version 7.1.1 Copyright (c) 2000-2025 the FFmpeg developers\nbuilt",
            Some("7.1.1"),
        ),
        ("ffmpeg version n6.0 Copyright", Some("6.0")),
        (
            "ffmpeg version 6.1.1-static https://johnvansickle.com/ffmpeg/",
            Some("6.1.1"),
        ),
        ("ffmpeg version 9.1 Copyright (c) 2000-2026", Some("9.1")),
        (
            "\nffmpeg version 4.4.2-0ubuntu0.22.04.1 Copyright",
            Some("4.4.2"),
        ),
        // A git build has no release number: kept whole.
        (
            "ffmpeg version N-117000-gabcdef123 Copyright",
            Some("N-117000-gabcdef123"),
        ),
        ("ffprobe version 7.1 Copyright", None),
        ("", None),
        ("command not found", None),
    ];
    for (text, want) in cases {
        assert_eq!(ffmpeg::parse_version(text).as_deref(), want, "{text:?}");
    }
}

#[test]
fn fr17_a_release_older_than_the_arguments_need_is_reported() {
    assert!(too_old("4.4.2"));
    assert!(!too_old("5.0"));
    assert!(!too_old("7.1.1"));
    // A git build can't be compared and isn't blamed.
    assert!(!too_old("N-117000-gabcdef123"));
}

#[test]
fn fr17_commands_are_paths_relative_to_storage() {
    let name = if cfg!(windows) {
        "bin/ffmpeg.exe"
    } else {
        "bin/ffmpeg"
    };
    assert_eq!(command_in(DOWNLOADED, "ffmpeg"), name);
    assert!(command_in("bin", "ffprobe").starts_with("bin/ffprobe"));
}

fn stub(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
fn fr17_remove_leaves_nothing() {
    let storage = tempfile::tempdir().unwrap();
    stub(&file_in(storage.path(), DOWNLOADED, "ffmpeg"), b"x");
    stub(&file_in(storage.path(), DOWNLOADED, "ffprobe"), b"x");
    stub(&storage.path().join("downloading/part"), b"x");
    // Something that isn't FFmpeg stays.
    stub(&storage.path().join("settings.json"), b"{}");
    ffmpeg::remove(storage.path()).unwrap();
    let mut left: Vec<_> = fs::read_dir(storage.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, ["settings.json"]);
    // Again, with nothing to remove.
    ffmpeg::remove(storage.path()).unwrap();
}

const GOOD: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn pin(over: impl FnOnce(&mut Pin)) -> Pin {
    let mut pin = Pin {
        os: "linux",
        arch: "x86_64",
        name: "Example LGPL build",
        version: "7.1",
        url: "https://github.com/example/ffmpeg-builds/releases/download/v7.1/ffmpeg.tar.gz",
        sha256: GOOD,
        archive: Archive::TarGz,
        ffmpeg: "ffmpeg-7.1/bin/ffmpeg",
        ffprobe: "ffmpeg-7.1/bin/ffprobe",
    };
    over(&mut pin);
    pin
}

#[test]
fn fr17_the_pinned_list_has_the_right_format() {
    // The real list is well formed, and holds the two builds the author chose (not macOS).
    assert_eq!(check_pins(ffmpeg::PINS), Vec::<String>::new());
    let machines: Vec<_> = ffmpeg::PINS
        .iter()
        .map(|p| (p.os, p.arch, p.archive))
        .collect();
    assert_eq!(
        machines,
        [
            ("windows", "x86_64", Archive::Zip),
            ("linux", "x86_64", Archive::TarXz)
        ]
    );
    // The build is named once in the address and the archive's folder, and the program is in it.
    for pin in ffmpeg::PINS {
        let folder = pin.ffmpeg.split('/').next().unwrap();
        assert!(pin.url.contains(folder), "{}", pin.name);
        assert!(pin.ffprobe.starts_with(folder));
    }
    assert_eq!(check_pins(&[pin(|_| {})]), Vec::<String>::new());
}

#[test]
fn fr17_a_malformed_pin_is_named() {
    let cases: Vec<(Pin, &str)> = vec![
        (pin(|p| p.sha256 = "ABC"), "checksum"),
        (pin(|p| p.sha256 = &GOOD[..63]), "checksum"),
        (
            pin(|p| p.sha256 = "0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef"),
            "checksum",
        ),
        (pin(|p| p.url = "http://github.com/x"), "https"),
        (pin(|p| p.url = "https://example.com/x"), "https"),
        (
            pin(|p| p.url = "https://github.com.evil.example/x"),
            "https",
        ),
        (pin(|p| p.os = "plan9"), "unknown OS"),
        (pin(|p| p.arch = "mips"), "unknown CPU"),
        (pin(|p| p.version = ""), "version"),
    ];
    for (bad, word) in cases {
        let problems = check_pins(&[bad]);
        assert!(
            problems.iter().any(|p| p.contains(word)),
            "{word}: {problems:?}"
        );
    }
    let twice = check_pins(&[pin(|_| {}), pin(|_| {})]);
    assert!(
        twice.iter().any(|p| p.contains("listed twice")),
        "{twice:?}"
    );
}

#[test]
fn fr17_the_pin_for_this_machine_is_found_by_os_and_cpu() {
    let list = [pin(|_| {}), pin(|p| p.os = "macos")];
    assert_eq!(
        pin_for(&list, "macos", "x86_64").map(|p| p.os),
        Some("macos")
    );
    assert!(pin_for(&list, "windows", "x86_64").is_none());
    assert!(pin_for(&[], "linux", "x86_64").is_none());
}

#[test]
fn fr17_sha256_matches_the_standard_vectors() {
    use bloom_core::sha256::{self, Sha256};
    assert_eq!(
        sha256::hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256::hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256::hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    // A million 'a', fed in uneven pieces: the block boundary and the length are right.
    let mut hash = Sha256::default();
    let piece = [b'a'; 997];
    let mut left = 1_000_000;
    while left > 0 {
        let take = left.min(piece.len());
        hash.update(&piece[..take]);
        left -= take;
    }
    assert_eq!(
        hash.finish_hex(),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
    assert!(ffmpeg::valid_sha256(&sha256::hex(b"x")));
}

fn archive_pin(kind: Archive, ffprobe: &'static str) -> Pin {
    pin(|p| {
        p.archive = kind;
        p.ffmpeg = "build-7.1/bin/ffmpeg";
        p.ffprobe = ffprobe;
    })
}

fn zip_of(path: &Path, files: &[(&str, &[u8])]) {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, bytes) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

fn targz_of(path: &Path, files: &[(&str, &[u8])]) {
    let gz =
        flate2::write::GzEncoder::new(fs::File::create(path).unwrap(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gz);
    for (name, bytes) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, name, *bytes).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap();
}

#[test]
fn fr17_a_zip_build_gives_up_its_two_programs() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("a.zip");
    zip_of(
        &archive,
        &[
            ("build-7.1/LICENSE", b"l"),
            ("build-7.1/bin/ffmpeg", b"the ffmpeg"),
            ("build-7.1/bin/ffprobe", b"the ffprobe"),
        ],
    );
    let into = dir.path().join("out");
    ffmpeg::unpack(
        &archive,
        &archive_pin(Archive::Zip, "build-7.1/bin/ffprobe"),
        &into,
    )
    .unwrap();
    assert_eq!(
        fs::read(into.join(ffmpeg::executable("ffmpeg"))).unwrap(),
        b"the ffmpeg"
    );
    assert_eq!(
        fs::read(into.join(ffmpeg::executable("ffprobe"))).unwrap(),
        b"the ffprobe"
    );
    // Nothing else was taken out.
    assert_eq!(fs::read_dir(&into).unwrap().count(), 2);
}

#[test]
fn fr17_a_tar_gz_build_gives_up_its_two_programs() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("a.tar.gz");
    targz_of(
        &archive,
        &[
            ("./build-7.1/bin/ffmpeg", b"the ffmpeg"),
            ("./build-7.1/bin/ffprobe", b"the ffprobe"),
            ("./build-7.1/doc/readme", b"r"),
        ],
    );
    let into = dir.path().join("out");
    ffmpeg::unpack(
        &archive,
        &archive_pin(Archive::TarGz, "build-7.1/bin/ffprobe"),
        &into,
    )
    .unwrap();
    assert_eq!(
        fs::read(into.join(ffmpeg::executable("ffmpeg"))).unwrap(),
        b"the ffmpeg"
    );
    assert_eq!(
        fs::read(into.join(ffmpeg::executable("ffprobe"))).unwrap(),
        b"the ffprobe"
    );
}

#[test]
fn fr17_an_archive_without_the_program_is_an_error_naming_it() {
    let dir = tempfile::tempdir().unwrap();
    let (zip, tgz) = (dir.path().join("a.zip"), dir.path().join("a.tar.gz"));
    zip_of(&zip, &[("other", b"x")]);
    targz_of(&tgz, &[("other", b"x")]);
    for (archive, kind) in [(&zip, Archive::Zip), (&tgz, Archive::TarGz)] {
        let error =
            ffmpeg::unpack(archive, &archive_pin(kind, ""), &dir.path().join("out")).unwrap_err();
        assert!(
            error.to_string().contains("build-7.1/bin/ffmpeg"),
            "{error}"
        );
    }
}

#[test]
fn fr17_a_file_that_is_not_an_archive_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let junk = dir.path().join("junk");
    fs::write(&junk, b"not an archive").unwrap();
    for kind in [Archive::Zip, Archive::TarGz, Archive::TarXz] {
        assert!(ffmpeg::unpack(&junk, &archive_pin(kind, ""), &dir.path().join("out")).is_err());
    }
}

#[test]
fn fr17_a_tar_xz_build_gives_up_its_two_programs() {
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("a.tar");
    {
        let mut tar = tar::Builder::new(fs::File::create(&plain).unwrap());
        for (name, bytes) in [
            ("build-7.1/bin/ffmpeg", &b"the ffmpeg"[..]),
            ("build-7.1/bin/ffprobe", &b"the ffprobe"[..]),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_cksum();
            tar.append_data(&mut header, name, bytes).unwrap();
        }
        tar.finish().unwrap();
    }
    let archive = dir.path().join("a.tar.xz");
    let mut from = std::io::BufReader::new(fs::File::open(&plain).unwrap());
    lzma_rs::xz_compress(&mut from, &mut fs::File::create(&archive).unwrap()).unwrap();
    let into = dir.path().join("out");
    ffmpeg::unpack(
        &archive,
        &archive_pin(Archive::TarXz, "build-7.1/bin/ffprobe"),
        &into,
    )
    .unwrap();
    assert_eq!(
        fs::read(into.join(ffmpeg::executable("ffmpeg"))).unwrap(),
        b"the ffmpeg"
    );
    assert_eq!(
        fs::read(into.join(ffmpeg::executable("ffprobe"))).unwrap(),
        b"the ffprobe"
    );
    // The decoded tar is not left behind.
    assert_eq!(fs::read_dir(&into).unwrap().count(), 2);
}
