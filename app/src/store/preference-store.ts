import { create } from "zustand";

import type { Result } from "../requests/client";

export interface PreferenceState {
  enabled: boolean;
  busy: boolean;
  error: string | null;
  load: () => Promise<boolean>;
  change: (enabled: boolean) => Promise<boolean>;
}

// Eine laufende Abfrage darf keine spätere Auswahl überschreiben.
export function createPreferenceStore(read: () => Promise<Result<boolean>>, write: (enabled: boolean) => Promise<Result<null>>) {
  return create<PreferenceState>()((set, get) => ({
    enabled: false,
    busy: false,
    error: null,
    load: async () => {
      if (get().busy) return false;
      set({ busy: true, error: null });
      const [enabled, error] = await read();
      set({ enabled: enabled === true, busy: false, error: error?.message ?? null });
      return !error;
    },
    change: async (enabled) => {
      if (get().busy) return false;
      set({ busy: true, error: null });
      const [, error] = await write(enabled);
      set({ busy: false, enabled: error ? get().enabled : enabled, error: error?.message ?? null });
      return !error;
    },
  }));
}
