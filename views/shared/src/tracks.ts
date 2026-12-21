// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Audio tracks and subtitles (FR-19, UI B8): what the Tracks menu offers, how a choice reaches
 * the play, and the captions drawn over the picture. Subtitles arrive as WebVTT text from
 * `bloom.subtitles` and are drawn by the viewer, not by a `<track>` element: a stream played
 * through Media Source Extensions has no file for one to point at.
 */
import type { AudioTrack, PlayResult, SubtitleTrack } from "@srctool/bloom-protocol";

export type Tracks = PlayResult["tracks"];

/** `audio` and `subtitle` are stream indexes; `subtitle: null` is "off", `undefined` the file's own. */
export interface TrackChoice {
  audio?: number;
  subtitle?: number | null;
}

/** The audio track that plays when none is chosen. */
export function defaultAudio(tracks: Tracks): number | undefined {
  return (tracks.audio.find((track) => track.default) ?? tracks.audio[0])?.id;
}

/** The audio track of `choice`, or the file's own. */
export function audioOf(tracks: Tracks, choice: TrackChoice): number | undefined {
  const wanted = choice.audio;
  return wanted !== undefined && tracks.audio.some((track) => track.id === wanted)
    ? wanted
    : defaultAudio(tracks);
}

/** The subtitle track of `choice`; `undefined` for off. */
export function subtitleOf(tracks: Tracks, choice: TrackChoice): SubtitleTrack | undefined {
  return typeof choice.subtitle === "number"
    ? tracks.subtitles.find((track) => track.id === choice.subtitle)
    : undefined;
}

/** What the menu shows for a track: "English", "Français (AC-3, 5.1)", "Track 2". */
export function trackLabel(track: AudioTrack | SubtitleTrack, position: number): string {
  const name = track.title ?? languageName(track.language) ?? `Track ${position + 1}`;
  const details: string[] = [];
  if (!track.title || languageName(track.language) === undefined) details.push(track.codec);
  if ("channels" in track && track.channels !== undefined)
    details.push(channelsName(track.channels));
  if ("image" in track && track.image) details.push("picture");
  return details.length ? `${name} (${details.join(", ")})` : name;
}

function channelsName(channels: number): string {
  return { 1: "mono", 2: "stereo", 6: "5.1", 8: "7.1" }[channels] ?? `${channels} channels`;
}

/** A language's name in the viewer's own language; the code when the webview doesn't know it. */
function languageName(code: string | undefined): string | undefined {
  if (!code) return undefined;
  try {
    const name = new Intl.DisplayNames([navigator.language], { type: "language" }).of(code);
    return name && name !== code ? name : code;
  } catch {
    return code;
  }
}

/** The track after `current` among `ids`, wrapping to the first; for the A and S keys. */
export function nextId(ids: readonly number[], current: number | undefined): number | undefined {
  if (ids.length === 0) return undefined;
  const at = current === undefined ? -1 : ids.indexOf(current);
  return ids[(at + 1) % ids.length];
}

/** The next subtitle choice among a file's tracks: each in turn, then off. */
export function nextSubtitle(tracks: Tracks, current: number | null | undefined): number | null {
  const ids = tracks.subtitles.map((track) => track.id);
  if (ids.length === 0) return null;
  if (typeof current !== "number" || !ids.includes(current)) return ids[0] ?? null;
  const at = ids.indexOf(current);
  return at + 1 < ids.length ? (ids[at + 1] ?? null) : null;
}

/** What a choice asks of the play. */
export type Change =
  /** Nothing FFmpeg or the player does differently. */
  | "none"
  /** `bloom.play.tracks` stops FFmpeg; the player asks for the next stream from where it is. */
  | "restream"
  /** A new `bloom.play`: the play can't take the choice as it is (direct, or a drawn picture). */
  | "replay";

/**
 * How `next` differs from `before` for a play that is `streamed` (remux or transcode) or direct.
 * Another audio track needs FFmpeg's `-map` (a direct `<video>` plays the file's own only), and a
 * picture subtitle is drawn into the video by a transcode, so choosing or leaving one starts the
 * play again. A text subtitle changes only what the viewer draws.
 */
export function changeFor(
  tracks: Tracks,
  streamed: boolean,
  before: TrackChoice,
  next: TrackChoice,
): Change {
  const audioChanged = audioOf(tracks, before) !== audioOf(tracks, next);
  const was = subtitleOf(tracks, before);
  const now = subtitleOf(tracks, next);
  const pictureChanged = (was?.image || now?.image) && was?.id !== now?.id;
  if (pictureChanged) return "replay";
  if (!audioChanged) return "none";
  return streamed ? "restream" : "replay";
}

/** One caption: text with the styling WebVTT allows, shown between two times (seconds). */
export interface Cue {
  start: number;
  end: number;
  text: string;
}

function seconds(stamp: string): number | undefined {
  const parts = stamp.trim().split(":");
  if (parts.length < 2 || parts.length > 3) return undefined;
  const numbers = parts.map(Number);
  if (numbers.some((n) => !Number.isFinite(n))) return undefined;
  const [h, m, s] = parts.length === 3 ? numbers : [0, ...numbers];
  return (h ?? 0) * 3600 + (m ?? 0) * 60 + (s ?? 0);
}

/** The cues of a WebVTT file, in order; what isn't a cue (the header, notes, styles) is skipped. */
export function parseVtt(vtt: string): Cue[] {
  const cues: Cue[] = [];
  const blocks = vtt
    .replace(/\r\n?/g, "\n")
    .replace(/^﻿/, "")
    .split(/\n{2,}/);
  for (const block of blocks) {
    const lines = block.split("\n");
    const at = lines.findIndex((line) => line.includes("-->"));
    if (at < 0 || at > 1) continue;
    const [from, rest] = (lines[at] ?? "").split("-->");
    const start = seconds(from ?? "");
    const end = seconds((rest ?? "").trim().split(/\s+/)[0] ?? "");
    const text = lines
      .slice(at + 1)
      .join("\n")
      .trimEnd();
    if (start === undefined || end === undefined || text === "") continue;
    cues.push({ start, end, text });
  }
  return cues;
}

/** The texts shown at `time`. */
export function cuesAt(cues: readonly Cue[], time: number): string[] {
  return cues.filter((cue) => cue.start <= time && time < cue.end).map((cue) => cue.text);
}

/** A run of caption text and the styling that applies to it. */
export interface CaptionRun {
  text: string;
  italic: boolean;
  bold: boolean;
  underline: boolean;
}

const ENTITIES: Record<string, string> = { amp: "&", lt: "<", gt: ">", nbsp: " " };

/** Cue text as runs: `<i>`, `<b>` and `<u>` are styling, entities are decoded, any other tag is dropped. */
export function runs(text: string): CaptionRun[] {
  const out: CaptionRun[] = [];
  const style = { italic: false, bold: false, underline: false };
  for (const part of text.split(/(<\/?[a-zA-Z][^>]*>)/)) {
    const tag = /^<(\/?)([a-zA-Z]+)[^>]*>$/.exec(part);
    if (tag) {
      const on = tag[1] !== "/";
      const name = (tag[2] ?? "").toLowerCase();
      if (name === "i") style.italic = on;
      else if (name === "b") style.bold = on;
      else if (name === "u") style.underline = on;
      continue;
    }
    const plain = part.replace(/&(amp|lt|gt|nbsp);/g, (_, name: string) => ENTITIES[name] ?? "");
    if (plain) out.push({ text: plain, ...style });
  }
  return out;
}
