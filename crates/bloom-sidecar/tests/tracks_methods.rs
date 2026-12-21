// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! FR-19: the audio track and subtitles a viewer picks. The host here plays `process` from the
//! `ffprobe` JSON of `bloom-core`'s tests and scripts what FFmpeg prints, so no FFmpeg is needed.

#![allow(clippy::unwrap_used)]

mod common;

use bloom_sidecar::Config;
use common::{Host, Script, ready};
use serde_json::{Value, json};

fn assert_matches(definition: &str, value: &Value) {
    let mut schema: Value =
        serde_json::from_str(include_str!("../../../protocol/schema/bloom.json")).unwrap();
    schema["$ref"] = json!(format!("#/definitions/{definition}"));
    let validator = jsonschema::validator_for(&schema).unwrap();
    let errors: Vec<String> = validator
        .iter_errors(value)
        .map(|e| e.to_string())
        .collect();
    assert!(errors.is_empty(), "{definition}: {errors:?} in {value}");
}

fn probe_json(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../bloom-core/tests/probe/{name}.json"));
    std::fs::read_to_string(path).unwrap()
}

/// WebKit on macOS: MP4 with H.264 and AAC, no Matroska.
fn webkit() -> Value {
    json!({
        "mime": ["video/mp4; codecs=\"avc1.640028\"", "video/mp4; codecs=\"mp4a.40.2\""],
        "mse": ["video/mp4; codecs=\"avc1.640028\"", "video/mp4; codecs=\"mp4a.40.2\""],
    })
}

struct Opened {
    host: Host,
    id: Value,
    _dir: tempfile::TempDir,
}

/// An MKV with two audio tracks (1 English, 2 French), an SRT (3) and a PGS (4) subtitle.
async fn opened() -> Opened {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.mkv"), b"x").unwrap();
    let mut host = ready(Config {
        project: Some(dir.path().to_path_buf()),
    })
    .await;
    host.ffprobe = Some(probe_json("mkv_h264_two_audio_srt"));
    let opened = host
        .execute("bloom.open", json!({ "root": "" }))
        .await
        .outcome
        .unwrap();
    let index = opened["indexId"].clone();
    host.wait_for(|p| p["indexId"] == index && p["done"] == json!(true))
        .await;
    let page = host
        .execute(
            "bloom.items",
            json!({ "indexId": index, "from": 0, "count": 10 }),
        )
        .await
        .outcome
        .unwrap();
    let id = page["items"][0]["id"].clone();
    Opened {
        host,
        id,
        _dir: dir,
    }
}

fn script(chunks: &[&[u8]], exit: Option<i64>) -> Script {
    Script {
        chunks: chunks.iter().map(|chunk| chunk.to_vec()).collect(),
        exit,
        ..Script::default()
    }
}

/// The streams every conversion FFmpeg was started with maps, in order.
fn maps(host: &Host) -> Vec<Vec<String>> {
    host.spawned
        .iter()
        .filter(|(command, args)| command == "ffmpeg" && args.iter().any(|arg| arg == "-movflags"))
        .map(|(_, args)| {
            args.windows(2)
                .filter(|pair| pair[0] == "-map")
                .map(|pair| pair[1].clone())
                .collect()
        })
        .collect()
}

async fn play(open: &mut Opened, extra: Value) -> Value {
    let mut params = json!({ "id": open.id, "caps": webkit() });
    for (key, value) in extra.as_object().unwrap() {
        params[key] = value.clone();
    }
    assert_matches("PlayParams", &params);
    open.host
        .execute("bloom.play", params)
        .await
        .outcome
        .unwrap()
}

#[tokio::test]
async fn fr19_the_play_lists_both_audio_tracks_and_both_subtitles() {
    let mut open = opened().await;
    open.host.ffmpeg.push_back(script(&[b"x"], Some(0)));
    let played = play(&mut open, json!({})).await;
    assert_matches("PlayResult", &played);
    let audio: Vec<_> = played["tracks"]["audio"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["id"].as_u64().unwrap(), t["default"].as_bool().unwrap()))
        .collect();
    assert_eq!(audio, [(1, true), (2, false)]);
    let subtitles: Vec<_> = played["tracks"]["subtitles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["id"].as_u64().unwrap(), t["image"].as_bool().unwrap()))
        .collect();
    assert_eq!(subtitles, [(3, false), (4, true)]);
}

#[tokio::test]
async fn fr19_a_chosen_audio_track_is_the_one_ffmpeg_maps() {
    let mut open = opened().await;
    open.host.ffmpeg.push_back(script(&[b"x"], Some(0)));
    let played = play(&mut open, json!({ "audioTrack": 2 })).await;
    assert_eq!(played["plan"], json!("remux"));
    assert_eq!(maps(&open.host), [["0:0", "0:2"]]);
}

#[tokio::test]
async fn fr19_switching_audio_stops_ffmpeg_and_the_next_stream_maps_the_new_track() {
    let mut open = opened().await;
    open.host.ffmpeg.push_back(script(&[b"first"], None));
    open.host.ffmpeg.push_back(script(&[b"second"], Some(0)));
    let played = play(&mut open, json!({})).await;
    let play_id = played["playId"].as_str().unwrap().to_owned();
    let first = played["streamId"].as_str().unwrap().to_owned();
    assert_eq!(maps(&open.host), [["0:0", "0:1"]]);

    let params = json!({ "playId": play_id, "audioTrack": 2 });
    assert_matches("TracksParams", &params);
    let switched = open
        .host
        .execute("bloom.play.tracks", params)
        .await
        .outcome
        .unwrap();
    assert_matches("TracksResult", &switched);
    assert!(
        open.host.closed.contains(&first),
        "the first stream is closed"
    );

    // The player's next stream, from where it is, has the new track.
    let seeked = open
        .host
        .execute("bloom.play.seek", json!({ "playId": play_id, "at": 30.0 }))
        .await
        .outcome
        .unwrap();
    assert_matches("SeekResult", &seeked);
    assert_eq!(maps(&open.host), [vec!["0:0", "0:1"], vec!["0:0", "0:2"]]);
}

#[tokio::test]
async fn fr19_the_same_track_again_leaves_ffmpeg_running() {
    let mut open = opened().await;
    open.host.ffmpeg.push_back(script(&[b"first"], None));
    let played = play(&mut open, json!({})).await;
    let play_id = played["playId"].as_str().unwrap().to_owned();
    let first = played["streamId"].as_str().unwrap().to_owned();
    open.host
        .execute(
            "bloom.play.tracks",
            json!({ "playId": play_id, "audioTrack": 1, "subtitle": 3 }),
        )
        .await
        .outcome
        .unwrap();
    assert!(!open.host.closed.contains(&first));
}

#[tokio::test]
async fn fr19_a_track_the_file_lacks_is_refused() {
    let mut open = opened().await;
    open.host.ffmpeg.push_back(script(&[b"first"], None));
    let played = play(&mut open, json!({})).await;
    let play_id = played["playId"].as_str().unwrap().to_owned();
    for params in [
        json!({ "playId": play_id, "audioTrack": 9 }),
        json!({ "playId": play_id, "audioTrack": 3 }),
        json!({ "playId": play_id, "subtitle": 1 }),
    ] {
        assert!(
            open.host
                .execute("bloom.play.tracks", params)
                .await
                .outcome
                .is_err()
        );
    }
}

#[tokio::test]
async fn fr19_a_picture_subtitle_cannot_be_added_to_a_remux_but_a_new_play_converts_and_burns_it() {
    let mut open = opened().await;
    open.host.ffmpeg.push_back(script(&[b"first"], None));
    let played = play(&mut open, json!({})).await;
    let play_id = played["playId"].as_str().unwrap().to_owned();
    let refused = open
        .host
        .execute(
            "bloom.play.tracks",
            json!({ "playId": play_id, "subtitle": 4 }),
        )
        .await
        .outcome;
    assert!(refused.is_err(), "a remux copies, it can't draw");

    open.host.ffmpeg.push_back(script(&[b"x"], Some(0)));
    let burned = play(&mut open, json!({ "subtitle": 4, "audioTrack": 2 })).await;
    assert_eq!(burned["plan"], json!("transcode"));
    let all: Vec<&Vec<String>> = open
        .host
        .spawned
        .iter()
        .filter(|(command, args)| command == "ffmpeg" && args.iter().any(|arg| arg == "-progress"))
        .map(|(_, args)| args)
        .collect();
    let args = all.last().unwrap();
    let at = args
        .iter()
        .position(|arg| arg == "-filter_complex")
        .unwrap();
    assert!(
        args[at + 1].starts_with("[0:0][0:4]overlay=eof_action=pass[burned];"),
        "{}",
        args[at + 1]
    );
    assert!(args.windows(2).any(|pair| pair == ["-map", "0:2"]));
}

#[tokio::test]
async fn fr19_a_text_track_comes_back_as_webvtt() {
    let mut open = opened().await;
    open.host.ffmpeg.push_back(script(
        &[b"1\n00:00:01,500 --> 00:00:03,000\nHello & <i>bye</i>\n\n"],
        Some(0),
    ));
    let params = json!({ "id": open.id, "track": 3 });
    assert_matches("SubtitlesParams", &params);
    let result = open
        .host
        .execute("bloom.subtitles", params)
        .await
        .outcome
        .unwrap();
    assert_matches("SubtitlesResult", &result);
    assert_eq!(
        result["vtt"],
        json!("WEBVTT\n\n00:00:01.500 --> 00:00:03.000\nHello &amp; <i>bye</i>\n\n")
    );
    // FFmpeg was asked for stream 3 as SRT.
    let (_, args) = open
        .host
        .spawned
        .iter()
        .rev()
        .find(|(command, _)| command == "ffmpeg")
        .unwrap();
    assert!(args.windows(2).any(|pair| pair == ["-map", "0:3"]));
    assert!(args.windows(2).any(|pair| pair == ["-f", "srt"]));
}

#[tokio::test]
async fn fr19_a_picture_track_and_a_missing_track_have_no_text() {
    let mut open = opened().await;
    for track in [4, 1, 99] {
        let result = open
            .host
            .execute("bloom.subtitles", json!({ "id": open.id, "track": track }))
            .await;
        assert!(result.outcome.is_err(), "track {track}");
    }
}
