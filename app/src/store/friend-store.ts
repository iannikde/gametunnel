// Zustand der Rolle „Mitspielen“: Hosts mit ihren Servern.
import { create } from "zustand";

import { onFriendStatus } from "../requests/events";
import {
  addHost,
  factorioAvailable,
  getFriendStatus,
  removeHost,
  startFactorio,
  type FriendStatus,
  type HostView,
  type ServerView,
} from "../requests/friend";

export function selectedHost(hosts: HostView[], id: string | null) {
  return hosts.find((host) => host.id === id) ?? hosts.find((host) => host.state.kind === "online") ?? hosts[0];
}

export function selectedServer(servers: ServerView[], id?: string) {
  const free = servers.filter((server) => !server.conflicts.length);
  return (
    servers.find((server) => server.id === id) ??
    free.find((server) => server.status === "online") ??
    free.find((server) => server.status === "unknown") ??
    free[0] ??
    servers[0]
  );
}

type GuideMode = "setup" | "saved" | "crossplay";

interface FriendState {
  status: FriendStatus | null;
  hostId: string | null;
  serverIds: Record<string, string>;
  guide: { key: string; mode: GuideMode } | null;
  hasFactorio: boolean;
  launching: boolean;
  selectHost: (hostId: string) => void;
  selectServer: (hostId: string, serverId: string) => void;
  showGuide: (key: string, mode: GuideMode) => void;
  launchFactorio: (hostId: string, serverId: string) => Promise<boolean>;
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
  const closed = { addOpen: false, addDraft: "", formError: null };

  function receiveStatus(status: FriendStatus) {
    const state = get();
    const known = state.addOpen && status.hosts.find((host) => host.id === state.addDraft);
    const host = selectedHost(status.hosts, known ? known.id : state.hostId);
    const serverIds = Object.fromEntries(
      status.hosts.flatMap((h) => {
        const id = selectedServer(h.servers, state.serverIds[h.id])?.id;
        return id ? [[h.id, id]] : [];
      }),
    );
    // Beim Start den ersten erreichbaren Freund wählen. Beim Eingeben und Kopieren nie umschalten.
    const keep = host && (known || state.hostId === host.id || host.state.kind === "online" || host.state.kind === "needs_password");
    set({ status, serverIds, hostId: keep ? host.id : null, ...(known && { ...closed, guide: null }) });
  }

  return {
    status: null,
    ...closed,
    hostId: null,
    serverIds: {},
    guide: null,
    hasFactorio: false,
    launching: false,
    passwordErrors: {},
    busy: false,
    error: null,

    start: async () => {
      if (started) return true;
      started = true;
      await onFriendStatus(receiveStatus);
      void factorioAvailable().then(([available]) => set({ hasFactorio: available === true }));
      const [status, error] = await getFriendStatus();
      if (status) {
        if (!get().status) receiveStatus(status);
      } else set({ error: error.message });
      return status !== null;
    },

    selectHost: (hostId) => set({ hostId, guide: null }),
    selectServer: (hostId, serverId) => set({ hostId, serverIds: { ...get().serverIds, [hostId]: serverId }, guide: null }),
    showGuide: (key, mode) => set({ guide: { key, mode } }),
    launchFactorio: async (hostId, serverId) => {
      if (get().launching || !get().hasFactorio) return false;
      set({ launching: true });
      const [, error] = await startFactorio(hostId, serverId);
      set({ launching: false, error: error?.message ?? null });
      return !error;
    },

    openAdd: (draft = "") => {
      if (draft && get().status?.hosts.some((host) => host.id === draft)) {
        set({ ...closed, hostId: draft, guide: null });
      } else set({ addOpen: true, addDraft: draft, formError: null });
    },

    closeAdd: () => set(closed),

    addHost: async (text, password) => {
      if (get().busy) return false;
      const draft = get().addDraft;
      set({ busy: true, formError: null });
      const [hostId, error] = await addHost(text, password.trim() || null);
      if (draft !== get().addDraft) set({ busy: false });
      else if (error) set({ busy: false, formError: error.message });
      else set({ ...closed, busy: false, hostId, guide: null });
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
