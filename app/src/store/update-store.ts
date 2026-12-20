// Die Suche läuft im Hintergrund. Nur eine ausdrückliche Auswahl startet die Installation.
import { create } from "zustand";

import { onUpdateProgress } from "../requests/events";
import { checkUpdate, installUpdate, updatesEnabled, type UpdateInfo } from "../requests/update";
import { useFriendStore } from "./friend-store";
import { useHostStore } from "./host-store";

const CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;

type UpdatePhase = "idle" | "checking" | "current" | "confirming" | "installing" | "installed";
type ConfirmUpdate = (info: UpdateInfo, connections: boolean) => Promise<boolean>;

interface UpdateState {
  enabled: boolean | null;
  phase: UpdatePhase;
  available: UpdateInfo | null;
  progress: number | null;
  error: string | null;
  start: () => Promise<boolean>;
  check: () => Promise<boolean>;
  postpone: () => void;
  install: (version: string, confirm: ConfirmUpdate) => Promise<boolean>;
}

function hasConnections() {
  return Boolean(useHostStore.getState().status?.enabled || useFriendStore.getState().status?.hosts.some((h) => h.state.kind === "online"));
}

export const useUpdateStore = create<UpdateState>()((set, get) => {
  async function check(manual: boolean) {
    const { enabled, phase } = get();
    if (!enabled || (phase !== "idle" && phase !== "current")) return false;
    set({ phase: "checking", ...(manual && { error: null }) });
    const [available, error] = await checkUpdate();
    if (error) {
      if (manual) set({ phase: "idle", available: null, error: error.message });
      else set({ phase: "idle" });
      return false;
    }
    set({ phase: available ? "idle" : "current", available, error: null });
    return true;
  }

  return {
    enabled: null,
    phase: "idle",
    available: null,
    progress: null,
    error: null,

    start: async () => {
      if (get().enabled !== null) return get().enabled === true;
      set({ enabled: false });
      const [enabled] = await updatesEnabled();
      if (!enabled) return false;
      set({ enabled: true });
      // Wie die Verbindung zum Dienst bleibt die Suche bis zum Beenden der App aktiv.
      setInterval(() => void check(false), CHECK_INTERVAL_MS);
      return check(false);
    },

    check: () => check(true),

    postpone: () => {
      if (get().phase === "idle") set({ available: null, error: null });
    },

    install: async (version, confirm) => {
      const { enabled, available, phase } = get();
      if (!enabled || !available || available.version !== version || phase !== "idle") return false;

      const connections = hasConnections();
      if (available.major || connections) {
        set({ phase: "confirming" });
        if (!(await confirm(available, connections))) {
          set({ phase: "idle" });
          return false;
        }
      }

      set({ phase: "installing", progress: null, error: null });
      const unlisten = await onUpdateProgress((percent) => {
        if (get().phase === "installing" && Number.isFinite(percent)) {
          set({ progress: Math.max(get().progress ?? 0, Math.min(100, Math.round(percent))) });
        }
      });
      const [, error] = await installUpdate(version, available.major, connections);
      unlisten();
      set({ phase: error ? "idle" : "installed", progress: null, error: error?.message ?? null });
      return !error;
    },
  };
});
