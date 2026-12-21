// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import type { Item } from "@srctool/bloom-protocol";

import { fakeSidecar } from "./sidecar.js";
import { around, KEEP_URLS, MediaUrls } from "./slides.js";

const item = (id: string, kind: Item["kind"] = "image"): Item => ({
  id,
  section: "",
  name: `${id}.png`,
  kind,
  size: 1,
  mtime: 0,
});

test("FR-8 the carousel's positions are the grid's, the shown one first, none past an end", () => {
  assert.deepEqual(around(5, 100, 2), [5, 6, 4, 7, 3]);
  assert.deepEqual(around(0, 3, 2), [0, 1, 2]);
  assert.deepEqual(around(2, 3, 2), [2, 1, 0]);
  assert.deepEqual(around(0, 0, 2), []);
});

test("NFR-4 the neighbours' addresses are fetched and their images preloaded", async () => {
  const asked: unknown[] = [];
  const preloaded: string[] = [];
  const sidecar = fakeSidecar({
    "bloom.media": (params) => {
      asked.push(params);
      return { url: `u:${(params as { id: string }).id}` };
    },
  });
  const urls = new MediaUrls(
    sidecar,
    (_id, url) => preloaded.push(url),
    () => {},
  );
  await urls.want([item("b"), item("c", "video"), item("a")]);
  assert.deepEqual(asked, [{ id: "b" }, { id: "c" }, { id: "a" }]);
  assert.deepEqual(preloaded, ["u:b", "u:a"], "videos aren't preloaded");
  assert.deepEqual(urls.get("b"), { url: "u:b" });

  await urls.want([item("a"), item("b")]);
  assert.equal(asked.length, 3, "what's held isn't asked for again");
});

test("FR-8 a file the host can't serve is reported, and asked for again when shown", async () => {
  let calls = 0;
  const sidecar = fakeSidecar({
    "bloom.media": () => {
      calls++;
      throw new Error("gone");
    },
  });
  let changes = 0;
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => changes++,
  );
  await urls.want([item("a")]);
  assert.deepEqual(urls.get("a"), { error: "gone" });
  assert.equal(changes, 1);
  await urls.want([item("a")]);
  assert.equal(calls, 2);
});

test("NFR-5 only the latest addresses are kept", async () => {
  const sidecar = fakeSidecar({ "bloom.media": () => ({ url: "u" }) });
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => {},
  );
  for (let i = 0; i <= KEEP_URLS; i++) await urls.want([item(String(i))]);
  assert.equal(urls.get("0"), undefined);
  assert.deepEqual(urls.get("1"), { url: "u" });
});

test("NFR-4 stepping on leaves the files no longer wanted unfetched", async () => {
  const asked: string[] = [];
  const sidecar = fakeSidecar({
    "bloom.media": (params) => {
      asked.push((params as { id: string }).id);
      return { url: "u" };
    },
  });
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => {},
  );
  const first = urls.want([item("a"), item("b"), item("c")]);
  const second = urls.want([item("x")]);
  await Promise.all([first, second]);
  assert.deepEqual(asked, ["a", "x"]);
});

test("FR-16 a video the webview plays directly is shown from the address bloom.play gives", async () => {
  const asked: unknown[] = [];
  const caps = { mime: ['video/mp4; codecs="avc1.640028"'], mse: [] };
  const sidecar = fakeSidecar({
    "bloom.play": (params) => {
      asked.push(params);
      return {
        playId: "p1",
        plan: "direct",
        url: "u:v",
        mime: "video/mp4",
        tracks: { audio: [], subtitles: [] },
      };
    },
  });
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => {},
    undefined,
    undefined,
    0,
    () => caps,
  );
  await urls.want([item("v", "video"), item("i")]);
  assert.deepEqual(asked, [{ id: "v", caps }]);
  assert.deepEqual(urls.get("v"), { url: "u:v" });
  // A picture still goes to bloom.media, which this sidecar doesn't serve.
  assert.deepEqual(urls.get("i"), { error: "The fake sidecar doesn't serve bloom.media." });
});

test("FR-16 a video that needs repacking or converting is shown from its stream", async () => {
  for (const plan of ["remux", "transcode"] as const) {
    const sidecar = fakeSidecar({
      "bloom.play": () => ({
        playId: "p1",
        plan,
        streamId: "s1",
        mime: "video/mp4",
        durationMs: 5000,
        tracks: { audio: [], subtitles: [] },
      }),
    });
    const urls = new MediaUrls(
      sidecar,
      () => {},
      () => {},
      undefined,
      undefined,
      0,
      () => ({ mime: [], mse: [] }),
    );
    await urls.want([item("v", "video")]);
    assert.deepEqual(urls.get("v"), {
      stream: { playId: "p1", streamId: "s1", mime: "video/mp4", durationMs: 5000 },
    });
  }
});

test("FR-16 a converted stream is read once: stepping away or closing stops its play", async () => {
  const stopped: unknown[] = [];
  let n = 0;
  const sidecar = fakeSidecar({
    "bloom.play": () => ({
      playId: `p${++n}`,
      plan: "remux",
      streamId: `s${n}`,
      mime: "video/mp4",
      tracks: { audio: [], subtitles: [] },
    }),
    "bloom.play.stop": (params) => {
      stopped.push(params);
      return {};
    },
  });
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => {},
    undefined,
    undefined,
    0,
    () => ({ mime: [], mse: [] }),
  );
  // The neighbour was asked for too, but isn't the shown one: its FFmpeg stops again.
  await urls.want([item("a", "video"), item("b", "video")]);
  assert.ok(urls.get("a") && "stream" in (urls.get("a") ?? {}));
  assert.equal(urls.get("b"), undefined);
  assert.deepEqual(stopped, [{ playId: "p2" }]);
  // Stepping to b lets go of a's play and starts b's.
  await urls.want([item("b", "video"), item("a", "video")]);
  assert.equal(urls.get("a"), undefined);
  assert.deepEqual(stopped, [{ playId: "p2" }, { playId: "p1" }, { playId: "p4" }]);
  urls.release();
  assert.deepEqual(stopped.at(-1), { playId: "p3" });
});

test("FR-16 a video nothing can play shows the sidecar's reason", async () => {
  const sidecar = fakeSidecar({
    "bloom.play": () => {
      throw new Error("Bloom can't play a.mkv without FFmpeg.");
    },
  });
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => {},
    undefined,
    undefined,
    0,
    () => ({ mime: [], mse: [] }),
  );
  await urls.want([item("v", "video")]);
  assert.deepEqual(urls.get("v"), { error: "Bloom can't play a.mkv without FFmpeg." });
});

test("FR-17 a video the sidecar can't play without FFmpeg is marked as needing it", async () => {
  for (const [code, needs] of [
    ["bloom-video-play-unsupported", true],
    ["bloom-ffmpeg-missing", true],
    ["bloom-ffmpeg-failed", false],
  ] as const) {
    const sidecar = fakeSidecar({
      "bloom.play": () => {
        throw Object.assign(new Error("Bloom can't play a.mkv without FFmpeg."), {
          data: { code },
        });
      },
    });
    const urls = new MediaUrls(
      sidecar,
      () => {},
      () => {},
      undefined,
      undefined,
      0,
      () => ({ mime: [], mse: [] }),
    );
    await urls.want([item("v", "video")]);
    const held = urls.get("v");
    assert.ok(held && "error" in held, code);
    assert.equal("needsFfmpeg" in held, needs, code);
  }
});

const sound = (id: string, name: string): Item => ({ ...item(id, "audio"), name });

test("FR-18 an audio file goes through bloom.play and is shown from the address it gives", async () => {
  const asked: unknown[] = [];
  const caps = { mime: ["audio/mpeg", 'audio/mp4; codecs="flac"'], mse: [] };
  const sidecar = fakeSidecar({
    "bloom.play": (params) => {
      asked.push(params);
      return {
        playId: "p1",
        plan: "direct",
        url: "u:song",
        mime: "audio/mpeg",
        tracks: { audio: [], subtitles: [] },
      };
    },
  });
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => {},
    undefined,
    undefined,
    0,
    () => caps,
  );
  await urls.want([sound("song", "song.mp3")]);
  assert.deepEqual(asked, [{ id: "song", caps }]);
  assert.deepEqual(urls.get("song"), { url: "u:song" });
});

test("FR-18 a WMA is played from the stream its conversion writes", async () => {
  const sidecar = fakeSidecar({
    "bloom.play": () => ({
      playId: "p1",
      plan: "transcode",
      streamId: "s1",
      mime: 'audio/mp4; codecs="mp4a.40.2"',
      durationMs: 183000,
      tracks: { audio: [], subtitles: [] },
    }),
  });
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => {},
    undefined,
    undefined,
    0,
    () => ({ mime: [], mse: ['audio/mp4; codecs="mp4a.40.2"'] }),
  );
  await urls.want([sound("w", "song.wma")]);
  assert.deepEqual(urls.get("w"), {
    stream: {
      playId: "p1",
      streamId: "s1",
      mime: 'audio/mp4; codecs="mp4a.40.2"',
      durationMs: 183000,
    },
  });
});

test("NFR-4 an audio neighbour's address is ready, and a converted one's FFmpeg waits for its turn", async () => {
  const preloaded: string[] = [];
  const stopped: unknown[] = [];
  const sidecar = fakeSidecar({
    "bloom.play": (params) => {
      const { id } = params as { id: string };
      return id === "flac"
        ? {
            playId: "p1",
            plan: "direct",
            url: "u:flac",
            mime: "audio/flac",
            tracks: { audio: [], subtitles: [] },
          }
        : {
            playId: "p2",
            plan: "transcode",
            streamId: "s2",
            mime: "audio/mp4",
            tracks: { audio: [], subtitles: [] },
          };
    },
    "bloom.play.stop": (params) => {
      stopped.push(params);
      return {};
    },
  });
  const urls = new MediaUrls(
    sidecar,
    (_id, url) => preloaded.push(url),
    () => {},
    undefined,
    undefined,
    0,
    () => ({ mime: [], mse: [] }),
  );
  await urls.want([sound("flac", "a.flac"), sound("wma", "b.wma")]);
  assert.deepEqual(urls.get("flac"), { url: "u:flac" });
  assert.equal(urls.get("wma"), undefined);
  assert.deepEqual(stopped, [{ playId: "p2" }]);
  // A sound is not decoded like a picture.
  assert.deepEqual(preloaded, []);
});

test("FR-18 audio with no FFmpeg and no way to play it is marked as needing FFmpeg", async () => {
  const sidecar = fakeSidecar({
    "bloom.play": () => {
      throw Object.assign(new Error("Bloom can't play a.wma without FFmpeg."), {
        data: { code: "bloom-video-play-unsupported" },
      });
    },
  });
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => {},
    undefined,
    undefined,
    0,
    () => ({ mime: [], mse: [] }),
  );
  await urls.want([sound("a", "a.wma")]);
  const held = urls.get("a");
  assert.ok(held && "error" in held);
  assert.equal("needsFfmpeg" in held, true);
});

test("FR-20 a picture the webview can't draw is asked from bloom.image, and a TIFF's pages are chosen", async () => {
  const asked: { id: string; page?: number }[] = [];
  const sidecar = fakeSidecar({
    "bloom.media": () => {
      throw new Error("bloom.media must not be asked for a TIFF");
    },
    "bloom.image": (params) => {
      const { id, page = 0 } = params as { id: string; page?: number };
      asked.push({ id, page });
      return { url: `d:${id}:${page}`, pages: id === "scan" ? 3 : 1 };
    },
  });
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => {},
  );
  const scan: Item = { ...item("scan"), name: "scan.tiff" };
  const photo: Item = { ...item("photo"), name: "photo.heic" };
  await urls.want([scan, photo]);
  assert.deepEqual(urls.get("scan"), { url: "d:scan:0", pages: 3, page: 0 });
  assert.deepEqual(urls.get("photo"), { url: "d:photo:0" }, "one page: no chooser");
  await urls.showPage(scan, 2);
  assert.deepEqual(urls.get("scan"), { url: "d:scan:2", pages: 3, page: 2 });
  assert.deepEqual(asked.at(-1), { id: "scan", page: 2 });
});

const TRACKS = {
  audio: [
    { id: 1, codec: "aac", language: "eng", default: true },
    { id: 2, codec: "aac", language: "fra", default: false },
  ],
  subtitles: [
    { id: 3, codec: "subrip", image: false },
    { id: 4, codec: "hdmv_pgs_subtitle", image: true },
  ],
};
const caps = { mime: [], mse: [] };

test("FR-19 another audio track of a converted video stops FFmpeg through bloom.play.tracks and the player restarts it", async () => {
  const calls: [string, unknown][] = [];
  const sidecar = fakeSidecar({
    "bloom.play": (params) => {
      calls.push(["bloom.play", params]);
      return { playId: "p1", plan: "remux", streamId: "s1", mime: "video/mp4", tracks: TRACKS };
    },
    "bloom.play.tracks": (params) => {
      calls.push(["bloom.play.tracks", params]);
      return {};
    },
  });
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => {},
    undefined,
    undefined,
    undefined,
    () => caps,
  );
  const movie = item("m", "video");
  await urls.want([movie]);
  assert.equal(
    await urls.choose(movie, { subtitle: 3 }),
    "none",
    "a text subtitle is the viewer's",
  );
  assert.equal(await urls.choose(movie, { audio: 2 }), "restream");
  assert.deepEqual(calls.at(-1), ["bloom.play.tracks", { playId: "p1", audioTrack: 2 }]);
  const held = urls.get("m");
  assert.deepEqual(held && "choice" in held ? held.choice : undefined, { subtitle: 3, audio: 2 });
  assert.equal(calls.filter(([name]) => name === "bloom.play").length, 1, "no new play");
});

test("FR-19 a direct play and a picture subtitle are played again with the choice", async () => {
  const asked: unknown[] = [];
  const sidecar = fakeSidecar({
    "bloom.play": (params) => {
      asked.push(params);
      const wanted = params as { audioTrack?: number };
      return wanted.audioTrack === undefined
        ? { playId: "p1", plan: "direct", url: "u", mime: "video/mp4", tracks: TRACKS }
        : { playId: "p2", plan: "remux", streamId: "s2", mime: "video/mp4", tracks: TRACKS };
    },
    "bloom.play.stop": () => ({}),
  });
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => {},
    undefined,
    undefined,
    undefined,
    () => caps,
  );
  const movie = item("m", "video");
  await urls.want([movie]);
  assert.deepEqual(urls.get("m") && "url" in (urls.get("m") ?? {}), true);
  assert.equal(await urls.choose(movie, { audio: 2 }), "replay");
  assert.deepEqual(asked.at(-1), { id: "m", caps, audioTrack: 2 });
  assert.ok("stream" in (urls.get("m") ?? {}), "now a stream");

  assert.equal(await urls.choose(movie, { subtitle: 4 }), "replay");
  assert.deepEqual(asked.at(-1), { id: "m", caps, audioTrack: 2, subtitle: 4 });
  // Stepping away and back asks with the choice again.
  asked.length = 0;
  await urls.want([item("x")]);
  await urls.want([movie]);
  assert.deepEqual(asked.at(-1), { id: "m", caps, audioTrack: 2, subtitle: 4 });
});
