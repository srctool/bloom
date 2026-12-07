// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * How views call `bloom.*` methods (`docs/design/03 - Protocol.md`).
 *
 * Plugin API v0 doesn't define how a view reaches its own sidecar, so views only know this
 * interface and the one adapter below can be replaced when Croft defines it.
 */
export interface Sidecar {
  call(method: string, params?: unknown): Promise<unknown>;
}

/** The part of the plugin API client the adapter needs. */
export interface Host {
  request(method: string, params?: unknown): Promise<unknown>;
}

/** Runs each method as the host command of the same name. */
export function commandSidecar(host: Host): Sidecar {
  return {
    call: (method, params) =>
      host.request(
        "commands.execute",
        params === undefined ? { id: method } : { id: method, args: params },
      ),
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
