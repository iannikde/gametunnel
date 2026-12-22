import { create } from "zustand";
import { relayConnect, relayDisconnect, relayStatus } from "../requests/relay";
import type { RelayView } from "../requests/generated/RelayView";

interface RelayState {
  relay: RelayView | null;
  busy: boolean;
  error: string | null;
  draft: string | null;
  edit: (address: string) => void;
  refresh: () => Promise<boolean>;
  connect: () => Promise<boolean>;
  disconnect: () => Promise<boolean>;
}

export const useRelayStore = create<RelayState>()((set, get) => {
  let revision = 0;
  async function change(action: typeof relayStatus) {
    if (get().busy) return false;
    ++revision;
    set({ busy: true, error: null });
    const [relay, error] = await action();
    if (error) {
      set({ busy: false, error: error.message });
      return false;
    }
    set({ busy: false, relay, draft: null });
    return true;
  }
  return {
    relay: null,
    busy: false,
    error: null,
    draft: null,
    edit: (draft) => {
      if (!get().busy) set({ draft, error: null });
    },
    refresh: async () => {
      if (get().busy) return false;
      const current = ++revision;
      const [relay, error] = await relayStatus();
      if (revision !== current) return false;
      if (error) {
        set({ error: error.message });
        return false;
      }
      set({ relay });
      return true;
    },
    connect: async () => {
      const url = (get().draft ?? get().relay?.url ?? "").trim();
      if (!url || get().busy) return false;
      if (/[@?#\\\s]/.test(url)) {
        set({ draft: "", error: "Nur die Adresse eingeben, ohne Zugangsdaten oder Schlüssel." });
        return false;
      }
      return change(() => relayConnect(url));
    },
    disconnect: () => change(relayDisconnect),
  };
});
