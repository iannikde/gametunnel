import { create } from "zustand";

import { pongEnabled, setPongEnabled } from "../requests/pong";

interface PongState {
  enabled: boolean;
  busy: boolean;
  error: string | null;
  load: () => Promise<boolean>;
  change: (enabled: boolean) => Promise<boolean>;
}

export const usePongStore = create<PongState>()((set, get) => ({
  enabled: false,
  busy: false,
  error: null,
  load: async () => {
    if (get().busy) return false;
    set({ busy: true, error: null });
    const [enabled, error] = await pongEnabled();
    set({ enabled: enabled === true, busy: false, error: error?.message ?? null });
    return !error;
  },
  change: async (enabled) => {
    if (get().busy) return false;
    set({ busy: true, error: null });
    const [, error] = await setPongEnabled(enabled);
    set({ busy: false, enabled: error ? get().enabled : enabled, error: error?.message ?? null });
    return !error;
  },
}));
