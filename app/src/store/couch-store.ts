// Fenster werden erst nach „Eigenes Spiel“ aufgelistet und beim Schließen wieder verworfen.
import { create } from "zustand";

import { couchOptions, couchStatus, openDriverPage, type CouchOptions } from "../requests/couch";
import { useHostStore } from "./host-store";

interface CouchState {
  options: CouchOptions | null;
  windowId: string;
  loading: boolean;
  error: string | null;
  status: string | null;
  refresh: () => Promise<boolean>;
  reset: () => void;
  choose: (windowId: string) => void;
  selectedWindow: () => { windowId: string; title: string } | null;
  openDriver: () => Promise<boolean>;
  startWindow: (confirm: (title: string) => Promise<boolean>) => Promise<boolean>;
  watch: (gameId: string) => () => void;
}

export const useCouchStore = create<CouchState>()((set, get) => {
  const empty = { options: null, windowId: "", loading: false, error: null };
  let selection = 0;
  let active: (() => void) | null = null;

  return {
    ...empty,
    status: null,
    refresh: async () => {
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
    choose: (windowId) => set({ windowId, error: null }),
    openDriver: async () => {
      const current = selection;
      const [, error] = await openDriverPage();
      if (current === selection) set({ error: error?.message ?? null });
      return !error;
    },
    selectedWindow: () => {
      const { options, windowId } = get();
      if (!options?.supported || !options.driver || !windowId) return null;
      const selected = options.windows.find(([id]) => id === windowId);
      if (!selected) return null;
      const title = selected[1].trim();
      if (options.windows.some(([id, name]) => id !== windowId && name.trim() === title)) {
        set({ error: "Mehrere Fenster heißen gleich. Minimiere die anderen und wähle „Erneut prüfen“." });
        return null;
      }
      return { windowId, title };
    },
    startWindow: async (confirm) => {
      const { options, windowId } = get();
      const selected = get().selectedWindow();
      if (!selected || !(await confirm(selected.title))) return false;
      if (get().options !== options || get().windowId !== windowId) return false;
      const game = await useHostStore.getState().startCouch(windowId);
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
