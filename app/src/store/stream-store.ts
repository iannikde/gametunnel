// Nur Auflösung und Bildrate überleben einen Neustart. Freigaben gehören zur jeweiligen Runde.
import { create } from "zustand";
import { couchQuality, streamSettings, type StreamSettings } from "../requests/couch";
import type { HostStatus } from "../requests/host";

const presets = {
  saver: { resolution: "p540", fps: "30" },
  balanced: { resolution: "p720", fps: "60" },
  quality: { resolution: "p1080", fps: "60" },
  auto: { resolution: "auto", fps: "auto" },
} as const satisfies Record<string, StreamSettings>;

export type StreamProfile = keyof typeof presets | "custom";

function matches(a: StreamSettings, b: StreamSettings) {
  return a.resolution === b.resolution && a.fps === b.fps;
}

function profileFor(settings: StreamSettings): StreamProfile {
  return (Object.keys(presets) as (keyof typeof presets)[]).find((key) => matches(settings, presets[key])) ?? "custom";
}

interface StreamState {
  settings: StreamSettings;
  profile: StreamProfile;
  gameId: string | null;
  busy: boolean;
  error: string | null;
  load: () => Promise<boolean>;
  sync: (game?: HostStatus["web_games"][number]) => void;
  choose: (gameId: string | null, profile: StreamProfile) => Promise<boolean>;
  customize: (gameId: string | null, values: Partial<StreamSettings>) => Promise<boolean>;
}

export const useStreamStore = create<StreamState>()((set, get) => {
  let pending: StreamSettings | null = null;

  async function save(gameId: string | null, profile: StreamProfile, settings: StreamSettings) {
    const current = get();
    if (current.busy || current.gameId !== gameId) return false;
    if (matches(current.settings, settings)) {
      if (profile === current.profile) return false;
      set({ profile, error: null });
      return true;
    }
    pending = settings;
    set({ busy: true, error: null });
    const [, error] = await couchQuality(gameId, settings);
    pending = null;
    // Eine zwischenzeitlich im Relay-Test übernommene Empfehlung hat Vorrang.
    if (get().gameId !== gameId || get().settings !== current.settings) {
      set({ busy: false });
      if (!get().gameId) void get().load();
      return false;
    }
    if (error) {
      set({ busy: false, error: error.message });
      return false;
    }
    set({ busy: false, settings, profile });
    return true;
  }

  return {
    settings: { resolution: "p1080", fps: "30" },
    profile: "custom",
    gameId: null,
    busy: false,
    error: null,
    load: async () => {
      if (get().busy || get().gameId) return false;
      set({ busy: true, error: null });
      const [settings, error] = await streamSettings();
      if (get().gameId) {
        set({ busy: false });
        return false;
      }
      if (error) {
        set({ busy: false, error: error.message });
        return false;
      }
      set({ busy: false, settings, profile: profileFor(settings) });
      return true;
    },
    sync: (game) => {
      const current = get();
      const gameId = game?.id ?? null;
      const settings = { resolution: game?.resolution ?? current.settings.resolution, fps: game?.fps ?? current.settings.fps };
      if (gameId === current.gameId && (matches(settings, current.settings) || (pending && matches(settings, pending)))) return;
      set({ gameId, settings, profile: profileFor(settings), error: null });
      // Pong hat keine Auflösung im Status. Der Relay-Test kann aber ein vollständiges Profil speichern.
      if (!gameId) void get().load();
    },
    choose: (gameId, profile) => save(gameId, profile, profile === "custom" ? get().settings : presets[profile]),
    customize: (gameId, values) => save(gameId, "custom", { ...get().settings, ...values }),
  };
});
