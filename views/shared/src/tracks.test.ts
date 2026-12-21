// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import {
  audioOf,
  changeFor,
  cuesAt,
  defaultAudio,
  nextId,
  nextSubtitle,
  parseVtt,
  runs,
  type Tracks,
  trackLabel,
} from "./tracks.js";

const tracks: Tracks = {
  audio: [
    { id: 1, codec: "aac", language: "eng", title: "English", channels: 2, default: true },
    { id: 2, codec: "ac3", language: "fra", channels: 6, default: false },
  ],
  subtitles: [
    { id: 3, codec: "subrip", language: "eng", image: false },
    { id: 4, codec: "hdmv_pgs_subtitle", language: "fra", image: true },
  ],
};

test("FR-19 the file's own audio track is the default one, and a choice must be a track of it", () => {
  assert.equal(defaultAudio(tracks), 1);
  assert.equal(audioOf(tracks, {}), 1);
  assert.equal(audioOf(tracks, { audio: 2 }), 2);
  assert.equal(audioOf(tracks, { audio: 9 }), 1);
  assert.equal(defaultAudio({ audio: [], subtitles: [] }), undefined);
});

test("FR-19 a track is labelled by its title, else its language, else its position", () => {
  assert.equal(trackLabel(tracks.audio[0] ?? fail(), 0), "English (stereo)");
  assert.match(trackLabel(tracks.audio[1] ?? fail(), 1), /(French|fra).*5\.1/);
  assert.equal(trackLabel({ id: 5, codec: "ass", image: false }, 2), "Track 3 (ass)");
  assert.match(trackLabel(tracks.subtitles[1] ?? fail(), 1), /picture/);
});

function fail(): never {
  throw new Error("missing track");
}

test("FR-19 the S key goes through the subtitles and then off, A through the audio tracks", () => {
  assert.equal(nextSubtitle(tracks, null), 3);
  assert.equal(nextSubtitle(tracks, 3), 4);
  assert.equal(nextSubtitle(tracks, 4), null);
  assert.equal(nextSubtitle({ audio: [], subtitles: [] }, null), null);
  assert.equal(nextId([1, 2], 1), 2);
  assert.equal(nextId([1, 2], 2), 1);
  assert.equal(nextId([1, 2], undefined), 1);
  assert.equal(nextId([], 1), undefined);
});

test("FR-19 what a choice changes: a text subtitle nothing, other audio a new stream or play, a picture a new play", () => {
  const none = {};
  assert.equal(changeFor(tracks, true, none, { subtitle: 3 }), "none");
  assert.equal(changeFor(tracks, false, none, { subtitle: 3 }), "none");
  assert.equal(changeFor(tracks, true, none, { audio: 1 }), "none", "the default again");
  assert.equal(changeFor(tracks, true, none, { audio: 2 }), "restream");
  assert.equal(changeFor(tracks, false, none, { audio: 2 }), "replay");
  assert.equal(changeFor(tracks, true, none, { subtitle: 4 }), "replay");
  assert.equal(changeFor(tracks, true, { subtitle: 4 }, { subtitle: null }), "replay");
  assert.equal(changeFor(tracks, true, { subtitle: 4 }, { subtitle: 3 }), "replay");
  assert.equal(changeFor(tracks, true, { subtitle: 4 }, { subtitle: 4, audio: 2 }), "restream");
});

const VTT = `WEBVTT

NOTE a comment

1
00:00:01.500 --> 00:00:03.000 line:90%
Hello <i>there</i>

00:01:00.000 --> 01:00:01.250
Second &amp; last
line two

bad --> block
nothing
`;

test("FR-19 WebVTT cues are read with their times and the header, notes and bad blocks skipped", () => {
  assert.deepEqual(parseVtt(VTT), [
    { start: 1.5, end: 3, text: "Hello <i>there</i>" },
    { start: 60, end: 3601.25, text: "Second &amp; last\nline two" },
  ]);
  assert.deepEqual(parseVtt(""), []);
  assert.deepEqual(parseVtt("WEBVTT\r\n\r\n00:00:01.000 --> 00:00:02.000\r\nA\r\n"), [
    { start: 1, end: 2, text: "A" },
  ]);
});

test("FR-19 the captions at a time are those whose span holds it, the end excluded", () => {
  const cues = parseVtt(VTT);
  assert.deepEqual(cuesAt(cues, 0), []);
  assert.deepEqual(cuesAt(cues, 1.5), ["Hello <i>there</i>"]);
  assert.deepEqual(cuesAt(cues, 2.99), ["Hello <i>there</i>"]);
  assert.deepEqual(cuesAt(cues, 3), []);
  assert.equal(cuesAt(cues, 61).length, 1);
});

test("FR-19 caption text keeps italics, bold and underline, decodes entities and drops other tags", () => {
  assert.deepEqual(runs("a <i>b</i> <b><u>c</u></b>"), [
    { text: "a ", italic: false, bold: false, underline: false },
    { text: "b", italic: true, bold: false, underline: false },
    { text: " ", italic: false, bold: false, underline: false },
    { text: "c", italic: false, bold: true, underline: true },
  ]);
  const plain = runs("Tom &amp; Jerry &lt;3 <c.red>x</c>");
  assert.equal(plain.map((run) => run.text).join(""), "Tom & Jerry <3 x");
});
