// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * How views call `bloom.*` methods (`docs/design/03 - Protocol.md`).
 *
 * Views only know this interface, so the way to the sidecar is one adapter.
 */
export interface Sidecar {
  call(method: string, params?: unknown): Promise<unknown>;
}

/** The part of the plugin API client the adapter needs. */
export interface Host {
  request(method: string, params?: unknown): Promise<unknown>;
}

/** Reaches this sprout's own sidecar with `sidecar.call` (ADR-66). */
export function hostSidecar(host: Host): Sidecar {
  return {
    call: (method, params) =>
      host.request("sidecar.call", params === undefined ? { method } : { method, params }),
  };
}

/** A sidecar for tests: one handler per method. */
export function fakeSidecar(handlers: Record<string, (params: unknown) => unknown>): Sidecar {
  return {
    call: async (method, params) => {
      const handler = handlers[method];
      if (!handler) {
        throw new Error(`The fake sidecar doesn't serve ${method}.`);
      }
      return handler(params);
    },
  };
}
