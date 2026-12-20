// Zustand der Rolle „Mitspielen“: Hosts mit ihren Servern.
import { create } from "zustand";

import { onFriendStatus } from "../requests/events";
import { addHost, getFriendStatus, removeHost, type FriendStatus } from "../requests/friend";

interface FriendState {
  status: FriendStatus | null;
  addOpen: boolean;
  /** Vorbefüllte ID, z. B. aus einem Einladungslink. */
  addDraft: string;
  formError: string | null;
  /** Fehler beim Passwort direkt am Host, je Host-ID. */
  passwordErrors: Record<string, string>;
  busy: boolean;
  error: string | null;
  start: () => Promise<boolean>;
  openAdd: (draft?: string) => void;
  closeAdd: () => void;
  addHost: (text: string, password: string) => Promise<boolean>;
  submitPassword: (hostId: string, password: string) => Promise<boolean>;
  removeHost: (id: string) => Promise<boolean>;
  dismissError: () => void;
}

export const useFriendStore = create<FriendState>()((set, get) => {
  let started = false;
  return {
    status: null,
    addOpen: false,
    addDraft: "",
    formError: null,
    passwordErrors: {},
    busy: false,
    error: null,

    start: async () => {
      if (started) return true;
      started = true;
      await onFriendStatus((status) => set({ status }));
      const [status, error] = await getFriendStatus();
      set(status ? { status } : { error: error.message });
      return status !== null;
    },

    openAdd: (draft = "") => set({ addOpen: true, addDraft: draft, formError: null }),

    closeAdd: () => set({ addOpen: false, addDraft: "", formError: null }),

    addHost: async (text, password) => {
      set({ busy: true, formError: null });
      const [, error] = await addHost(text, password.trim() || null);
      set({ busy: false, formError: error?.message ?? null, addOpen: error ? get().addOpen : false });
      return !error;
    },

    submitPassword: async (hostId, password) => {
      if (!password.trim()) {
        set({ passwordErrors: { ...get().passwordErrors, [hostId]: "Bitte das Passwort vom Host eingeben." } });
        return false;
      }
      set({ busy: true });
      const [, error] = await addHost(hostId, password);
      const rest = Object.fromEntries(Object.entries(get().passwordErrors).filter(([id]) => id !== hostId));
      set({ busy: false, passwordErrors: error ? { ...rest, [hostId]: error.message } : rest });
      return !error;
    },

    removeHost: async (id) => {
      const [, error] = await removeHost(id);
      if (error) set({ error: error.message });
      return !error;
    },

    dismissError: () => set({ error: null }),
  };
});
