// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import type { Item } from "@srctool/bloom-protocol";

import { hostImages } from "./hostimages.js";
import { fakeSidecar } from "./sidecar.js";
import { MediaUrls } from "./slides.js";
import type { Show, ThumbLoader } from "./thumbs.js";
import { GridWindow } from "./window.js";

/** A host whose `fs.imageUrl` answers come from `answers`, and that the test can notify. */
function host(answers: Record<string, unknown>) {
  const asked: { uri: string; size: string }[] = [];
  let notify: (params: unknown) => void = () => {};
  const imageHost = {
    async request(method: string, params?: unknown) {
      if (method === "projects.active") return { project: { id: "p1" } };
      if (method !== "fs.imageUrl") throw new Error(method);
      const { uri, size } = params as { uri: string; size: string };
      asked.push({ uri, size });
      const answer = answers[uri.split("/").at(-1) ?? ""];
      if (answer instanceof Error) throw answer;
      return answer ?? { state: "failed" };
    },
    onNotification(_method: string, handler: (params: unknown) => void) {
      notify = handler;
    },
  };
  return { images: hostImages(imageHost), asked, notify: (params: unknown) => notify(params) };
}

const item = (name: string, kind: Item["kind"] = "image"): Item => ({
  id: name,
  section: "trip",
  name,
  kind,
  size: 1,
  mtime: 0,
});

const tick = () => new Promise((resolve) => setImmediate(resolve));

test("FR-4 the host is asked for the project file's address at the size wanted", async () => {
  const { images, asked } = host({
    "a.jpg": { state: "ready", url: "sprout://x/a" },
    "b.jpg": { state: "pending" },
    "c.jpg": { state: "failed" },
    "d.jpg": new Error("refused"),
  });
  assert.deepEqual(await images.ask(item("a.jpg"), "grid"), {
    state: "ready",
    url: "sprout://x/a",
  });
  assert.deepEqual(await images.ask(item("b.jpg"), "carousel"), { state: "pending" });
  assert.deepEqual(await images.ask(item("c.jpg"), "grid"), { state: "failed" });
  assert.deepEqual(
    await images.ask(item("d.jpg"), "grid"),
    { state: "failed" },
    "a refusal falls back",
  );
  assert.deepEqual(asked[0], { uri: "croft://local/p1/trip/a.jpg", size: "grid" });
  assert.equal(asked[1]?.size, "carousel");
});

test("FR-8 a picture the host made later is passed on once, for the file and size asked", async () => {
  const { images, notify } = host({});
  const got: string[] = [];
  images.ready(item("b.jpg"), "carousel", (url) => got.push(url));
  await tick();
  notify({ uri: "croft://local/p1/trip/b.jpg", size: "grid", url: "wrong-size" });
  notify({ uri: "croft://local/p1/trip/other.jpg", size: "carousel", url: "wrong-file" });
  notify({ uri: "croft://local/p1/trip/b.jpg", size: "carousel", url: "right" });
  notify({ uri: "croft://local/p1/trip/b.jpg", size: "carousel", url: "again" });
  assert.deepEqual(got, ["right"]);
});

function media(answers: Record<string, unknown>, pendingMs = 5) {
  const h = host(answers);
  const sidecarCalls: string[] = [];
  const sidecar = fakeSidecar({
    "bloom.media": (params) => {
      sidecarCalls.push((params as { id: string }).id);
      return { url: `sidecar:${(params as { id: string }).id}` };
    },
  });
  const preloaded: string[] = [];
  let changes = 0;
  const urls = new MediaUrls(
    sidecar,
    (_id, url) => preloaded.push(url),
    () => changes++,
    undefined,
    h.images,
    pendingMs,
  );
  return { urls, h, sidecarCalls, preloaded, changes: () => changes };
}

test("FR-8 a picture the host has ready is shown from it, marked reduced, and bloom.media isn't asked", async () => {
  const { urls, sidecarCalls, preloaded } = media({ "a.jpg": { state: "ready", url: "host:a" } });
  await urls.want([item("a.jpg")]);
  assert.deepEqual(urls.get("a.jpg"), { url: "host:a", reduced: true });
  assert.deepEqual(sidecarCalls, []);
  assert.deepEqual(preloaded, ["host:a"]);
});

test("FR-8 a file the host can't make falls back to bloom.media, and a video never asks the host", async () => {
  const { urls, h, sidecarCalls } = media({ "a.png": { state: "failed" } });
  await urls.want([item("a.png"), item("v.mp4", "video")]);
  assert.deepEqual(urls.get("a.png"), { url: "sidecar:a.png" });
  assert.deepEqual(urls.get("v.mp4"), { url: "sidecar:v.mp4" });
  assert.deepEqual(sidecarCalls, ["a.png", "v.mp4"]);
  assert.equal(h.asked.length, 1, "only the picture was asked about");
});

test("FR-8 while the host makes the picture nothing is shown, then it arrives and is shown", async () => {
  const { urls, h, sidecarCalls, changes } = media({ "b.jpg": { state: "pending" } }, 1000);
  await urls.want([item("b.jpg")]);
  await tick();
  assert.equal(urls.get("b.jpg"), undefined, "the viewer keeps its loading state");
  const before = changes();
  h.notify({ uri: "croft://local/p1/trip/b.jpg", size: "carousel", url: "host:b" });
  assert.deepEqual(urls.get("b.jpg"), { url: "host:b", reduced: true });
  assert.ok(changes() > before);
  assert.deepEqual(sidecarCalls, []);
  await urls.want([item("b.jpg")]);
  assert.equal(h.asked.length, 1, "a held picture isn't asked for again");
});

test("FR-8 a picture still pending after the wait is fetched from bloom.media instead", async () => {
  const { urls, sidecarCalls } = media({ "b.jpg": { state: "pending" } }, 5);
  await urls.want([item("b.jpg")]);
  await new Promise((resolve) => setTimeout(resolve, 40));
  assert.deepEqual(urls.get("b.jpg"), { url: "sidecar:b.jpg" });
  assert.deepEqual(sidecarCalls, ["b.jpg"]);
});

test("FR-8 looking closer swaps the reduced picture for the original", async () => {
  const { urls, sidecarCalls } = media({ "a.jpg": { state: "ready", url: "host:a" } });
  await urls.want([item("a.jpg")]);
  await urls.original(item("a.jpg"));
  assert.deepEqual(urls.get("a.jpg"), { url: "sidecar:a.jpg" });
  await urls.original(item("a.jpg"));
  assert.deepEqual(sidecarCalls, ["a.jpg"], "an original is fetched once");
});

function grid(answers: Record<string, unknown>) {
  const h = host(answers);
  const requests: { ids: string[]; show: Show }[] = [];
  const sidecar = fakeSidecar({
    "bloom.items": () => ({
      items: ["a.jpg", "b.jpg", "c.jpg", "v.mp4"].map((name) =>
        item(name, name.endsWith(".mp4") ? "video" : "image"),
      ),
    }),
  });
  const thumbs: ThumbLoader = {
    async load(_indexId, ids, _size, show) {
      requests.push({ ids, show });
      return { async cancel() {} };
    },
  };
  return { window: new GridWindow(sidecar, thumbs, () => {}, undefined, h.images), requests };
}

test("FR-4 a grid picture the host has is used as the thumbnail and not asked of the sidecar", async () => {
  const { window, requests } = grid({
    "a.jpg": { state: "ready", url: "host:a" },
    "b.jpg": { state: "pending" },
    "c.jpg": { state: "failed" },
  });
  window.open("1");
  await window.show([0, 1, 2, 3], [], 3);
  assert.equal(window.thumb("a.jpg"), "host:a");
  assert.deepEqual(
    requests[0]?.ids,
    ["b.jpg", "c.jpg", "v.mp4"],
    "pending, failed and video go on as before",
  );
});

test("FR-4 when the host has them all, the sidecar's thumbnail queue isn't started", async () => {
  const { window, requests } = grid({
    "a.jpg": { state: "ready", url: "host:a" },
    "b.jpg": { state: "ready", url: "host:b" },
    "c.jpg": { state: "ready", url: "host:c" },
  });
  window.open("1");
  await window.show([0, 1, 2], [], 3);
  assert.equal(requests.length, 0);
  assert.equal(window.thumb("c.jpg"), "host:c");
});
