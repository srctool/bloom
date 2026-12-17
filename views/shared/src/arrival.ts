// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The carousel view's side of a layout switch (AC-3): follow the filter it was given, and open on
 * the file once the index has it. The walk may still be running, so that can take a while.
 */
import type { FilterEvent, PositionResult } from "@srctool/bloom-protocol";

import type { Carousel } from "./carousel.js";
import { EVERYTHING } from "./filter.js";
import type { FolderState, Following } from "./folder.js";
import type { Sidecar } from "./sidecar.js";
import type { Place } from "./workbench.js";

export class Arrival {
  #sidecar: Sidecar;
  #carousel: Carousel;
  #following: Promise<Following>;
  #folder: FolderState | undefined;
  /** Not opened yet. A view told nothing shows the first item. */
  #pending: Place | undefined = { position: 0, query: EVERYTHING };
  /** Where `back` returns to. */
  #last: Place = { position: 0, query: EVERYTHING };
  /** Raised by each switch, so an earlier one is dropped. */
  #turn = 0;

  constructor(sidecar: Sidecar, carousel: Carousel, following: Promise<Following>) {
    this.#sidecar = sidecar;
    this.#carousel = carousel;
    this.#following = following;
  }

  /** The filter the carousel is reading through, for the way back. */
  get query(): FilterEvent {
    return this.#last.query;
  }

  async go(place: Place): Promise<void> {
    const turn = ++this.#turn;
    this.#pending = undefined;
    const following = await this.#following;
    if (turn !== this.#turn) return;
    // Following the old file while the folder is read anew would fight with the new place.
    this.#carousel.close();
    // Another filter is being read from here on, so what arrives next is in its order.
    const reading = following.query(place.query);
    this.#pending = place;
    this.#last = place;
    await reading;
  }

  /** The carousel layout is current, without saying where to go. */
  back(): Promise<void> {
    return this.#carousel.position === undefined ? this.go(this.#last) : Promise.resolve();
  }

  /** The grid layout is current: nothing may keep playing behind it. */
  leave(): void {
    this.#turn++;
    this.#pending = undefined;
    const id = this.#carousel.item?.id;
    const position = this.#carousel.close();
    if (position !== undefined) {
      const { query } = this.#last;
      this.#last = id === undefined ? { position, query } : { position, id, query };
    }
  }

  /** Call after the carousel has been told of the folder. */
  async folder(state: FolderState): Promise<void> {
    this.#folder = state;
    await this.#open();
  }

  async #open(): Promise<void> {
    const place = this.#pending;
    const folder = this.#folder;
    if (!place || !folder || folder.kind === "failed" || folder.total === 0) return;
    let position = place.position;
    if (place.id !== undefined) {
      try {
        const params = { indexId: folder.indexId, id: place.id };
        position = ((await this.#sidecar.call("bloom.position", params)) as PositionResult).index;
      } catch {
        // Not walked to yet; once the walk has ended, it's gone.
        if (folder.kind === "walking") return;
      }
    } else if (folder.kind === "walking" && position >= folder.total) return;
    if (this.#pending !== place) return;
    this.#pending = undefined;
    await this.#carousel.open(position);
  }
}
