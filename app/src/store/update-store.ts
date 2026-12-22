// Die Suche läuft im Hintergrund. Nur eine ausdrückliche Auswahl startet die Installation.
import { create } from "zustand";

import { onUpdateProgress } from "../requests/events";
import {
  checkUpdate,
  experimentalUpdates,
  installUpdate,
  setExperimentalUpdates,
  updatesEnabled,
  type UpdateInfo,
} from "../requests/update";
import { useFriendStore } from "./friend-store";
import { useHostStore } from "./host-store";

const CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;

type UpdatePhase = "idle" | "checking" | "current" | "confirming" | "installing" | "installed";
type ConfirmUpdate = (info: UpdateInfo, connections: boolean) => Promise<boolean>;

interface UpdateState {
  enabled: boolean | null;
  experimental: boolean | null;
  experimentalUnavailable: boolean;
  stable: string | null;
  phase: UpdatePhase;
  available: UpdateInfo | null;
  progress: number | null;
  error: string | null;
  start: () => Promise<boolean>;
  check: () => Promise<boolean>;
  setExperimental: (enabled: boolean) => Promise<boolean>;
  postpone: () => void;
  install: (version: string, confirm: ConfirmUpdate) => Promise<boolean>;
}

function hasConnections() {
  return Boolean(useHostStore.getState().status?.enabled || useFriendStore.getState().status?.hosts.some((h) => h.state.kind === "online"));
}

export const useUpdateStore = create<UpdateState>()((set, get) => {
  async function check(manual: boolean, preference?: boolean) {
    const { enabled, phase, experimental } = get();
    if (!enabled || (phase !== "idle" && phase !== "current")) return false;
    if (preference !== undefined && (experimental === null || experimental === preference)) return false;
    // Ab jetzt ist das bisherige Angebot ungültig, auch wenn die neue Suche fehlschlägt.
    set({ phase: "checking", available: null, stable: null, experimentalUnavailable: false, error: null });
    if (preference !== undefined) {
      const [, error] = await setExperimentalUpdates(preference);
      if (error) {
        set({ phase: "idle", error: error.message });
        return false;
      }
      set({ experimental: preference });
    } else if (experimental === null) {
      const [saved, error] = await experimentalUpdates();
      if (error) {
        set({ phase: "idle", error: error.message });
        return false;
      }
      set({ experimental: saved });
    }

    const [result, error] = await checkUpdate();
    if (
      error ||
      !result?.stable ||
      typeof result.experimental_unavailable !== "boolean" ||
      (result.available?.experimental && !get().experimental)
    ) {
      set({ phase: "idle", error: manual ? (error?.message ?? "Das Suchergebnis ist ungültig. Starte GameTunnel neu.") : null });
      return false;
    }
    const { available, stable, experimental_unavailable: experimentalUnavailable } = result;
    set({ phase: available || experimentalUnavailable ? "idle" : "current", available, stable, experimentalUnavailable });
    return true;
  }

  return {
    enabled: null,
    experimental: null,
    experimentalUnavailable: false,
    stable: null,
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
    setExperimental: (enabled) => check(true, enabled),

    postpone: () => {
      if (get().phase === "idle") set({ available: null, error: null });
    },

    install: async (version, confirm) => {
      const { enabled, available, phase } = get();
      if (!enabled || !available || available.version !== version || phase !== "idle") return false;

      const connections = hasConnections();
      if (available.major || available.experimental || connections) {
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
      const [, error] = await installUpdate(available, connections);
      unlisten();
      set({ phase: error ? "idle" : "installed", progress: null, error: error?.message ?? null });
      return !error;
    },
  };
});
