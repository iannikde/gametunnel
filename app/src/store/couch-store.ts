// Fenster werden erst nach „Eigenes Spiel“ aufgelistet und beim Schließen wieder verworfen.
import { create } from "zustand";

import {
  couchOptions,
  couchStatus,
  installDriver,
  openDriverPage,
  type CouchOptions,
  type StreamFps,
  type StreamResolution,
} from "../requests/couch";
import { useHostStore } from "./host-store";
import { useUpdateStore } from "./update-store";

interface CouchState {
  options: CouchOptions | null;
  windowId: string;
  shareAudio: boolean;
  resolution: StreamResolution;
  fps: StreamFps;
  setFps: (fps: StreamFps) => void;
  setResolution: (resolution: StreamResolution) => void;
  setAudio: (shareAudio: boolean) => void;
  loading: boolean;
  installingDriver: boolean;
  error: string | null;
  status: string | null;
  refresh: () => Promise<boolean>;
  reset: () => void;
  choose: (windowId: string) => void;
  selectedWindow: () => { windowId: string; title: string } | null;
  openDriver: () => Promise<boolean>;
  setupDriver: (confirm: () => Promise<boolean>) => Promise<boolean>;
  startWindow: (confirm: (title: string) => Promise<boolean>) => Promise<boolean>;
  watch: (gameId: string) => () => void;
}

function inWindowSetup() {
  const { dialog, addStep } = useHostStore.getState();
  return dialog === "add-server" && addStep === "window";
}

export const useCouchStore = create<CouchState>()((set, get) => {
  const empty = {
    options: null,
    resolution: "p1080" as const,
    fps: "30" as const,
    shareAudio: false,
    windowId: "",
    loading: false,
    error: null,
  };
  let selection = 0;
  let active: (() => void) | null = null;
  let confirmingDriver = false;

  function canInstall(options: CouchOptions) {
    if (!inWindowSetup() || get().options !== options || useHostStore.getState().busy || get().installingDriver) return false;
    const phase = useUpdateStore.getState().phase;
    if (phase === "confirming" || phase === "installing" || phase === "installed") {
      set({ error: "Warte, bis das GameTunnel-Update abgeschlossen ist." });
      return false;
    }
    return true;
  }

  return {
    ...empty,
    status: null,
    installingDriver: false,
    refresh: async () => {
      if (get().installingDriver) return false;
      const current = ++selection;
      set({ ...empty, loading: true });
      const [options, error] = await couchOptions();
      if (current !== selection) return false;
      set({ loading: false, options, error: error?.message ?? null });
      return !!options;
    },
    reset: () => {
      ++selection;
      set(empty);
    },
    choose: (windowId) => set({ windowId, shareAudio: false, error: null }),
    setFps: (fps) => set({ fps }),
    setResolution: (resolution) => set({ resolution }),
    setAudio: (shareAudio) => set({ shareAudio: !!get().windowId && shareAudio }),
    openDriver: async () => {
      if (get().installingDriver) return false;
      const current = selection;
      const [, error] = await openDriverPage();
      if (current === selection) set({ error: error?.message ?? null });
      return !error;
    },
    setupDriver: async (confirm) => {
      const { options } = get();
      if (!options?.supported || options.driver || options.restart_required || confirmingDriver || !canInstall(options)) return false;
      const current = selection;
      confirmingDriver = true;
      const accepted = await confirm();
      confirmingDriver = false;
      if (!accepted || current !== selection || !canInstall(options)) return false;

      // Das Setup läuft auch dann nur einmal, wenn der Dialog geschlossen und erneut geöffnet wird.
      ++selection;
      set({ installingDriver: true, error: null });
      const [result, error] = await installDriver();
      set({ installingDriver: false });
      if (!inWindowSetup()) return !error;
      if (error) {
        set({ options, error: error.message });
        return false;
      }
      if (result === "ready") return get().refresh();
      set({ options: { ...options, restart_required: true } });
      return true;
    },
    selectedWindow: () => {
      const { options, windowId } = get();
      if (!options?.supported || !options.driver || options.restart_required || !windowId) return null;
      const selected = options.windows.find(([id]) => id === windowId);
      if (!selected) return null;
      const title = selected[1].trim();
      if (options.windows.some(([id, name]) => id !== windowId && name.trim() === title)) {
        set({ error: "Mehrere Fenster heißen gleich. Schließe die anderen mit diesem Titel und wähle „Erneut prüfen“." });
        return null;
      }
      return { windowId, title };
    },
    startWindow: async (confirm) => {
      const current = get();
      const selected = get().selectedWindow();
      if (!selected || !(await confirm(selected.title))) return false;
      if (get() !== current) return false;
      const { windowId, shareAudio, resolution, fps } = current;
      const game = await useHostStore.getState().startCouch(windowId, shareAudio, resolution, fps);
      return game !== null;
    },
    watch: (gameId) => {
      active?.();
      let timer: ReturnType<typeof setTimeout>;
      function stop() {
        clearTimeout(timer);
        if (active === stop) {
          active = null;
          set({ status: null });
        }
      }
      async function read() {
        const [status, error] = await couchStatus(gameId);
        if (active !== stop) return;
        set({ status: error?.message ?? status });
        timer = setTimeout(() => void read(), 1000);
      }
      active = stop;
      void read();
      return stop;
    },
  };
});
