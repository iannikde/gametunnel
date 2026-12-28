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
import { readSavedGames, writeSavedGames, type SavedGame } from "../requests/saved-games";

export function selectedHost(hosts: HostView[], id: string | null) {
  const first = (kind: HostView["state"]["kind"]) => hosts.find((host) => host.state.kind === kind);
  return hosts.find((host) => host.id === id) ?? first("online") ?? first("present") ?? hosts[0];
}

export type Invitation = { hostId: string; inviteId: string };

export function activeGame(status: FriendStatus | null, { hostId, inviteId }: Invitation) {
  const host = status?.hosts.find((item) => item.id === hostId && item.state.kind === "online");
  return host?.web_invites.find((game) => game.id === inviteId);
}

/** Unveränderte Statusmeldungen dürfen übergangene Einladungen nicht erneut zeigen. */
export function pendingInvites(status: FriendStatus, previous: FriendStatus | null, pending: Invitation[]) {
  const retained = pending.filter((entry) => activeGame(status, entry));
  for (const host of status.hosts) {
    if (host.state.kind !== "online") continue;
    for (const game of host.web_invites) {
      const entry = { hostId: host.id, inviteId: game.id };
      if (!activeGame(previous, entry)) retained.push(entry);
    }
  }
  return retained;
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

function target(host: HostView, server: ServerView) {
  return JSON.stringify([server.profile_id, host.loopback, server.ports[0]?.port]);
}

export function matchesGame(game: SavedGame, host: HostView, server: ServerView) {
  return game.hostId === host.id && game.serverId === server.id && game.target === target(host, server);
}

/** Nur bei der ersten Auswahl pro Verbindung. Eine manuelle Auswahl hat immer Vorrang. */
function preferredServer(host: HostView, games: SavedGame[]) {
  for (const game of games) {
    if (game.hostId !== host.id) continue;
    const server = host.servers.find((item) => matchesGame(game, host, item));
    if (server && !server.conflicts.length && server.status !== "offline") return server.id;
  }
}

interface FriendState {
  status: FriendStatus | null;
  invitations: Invitation[];
  acknowledge: (invitation: Invitation) => void;
  hostId: string | null;
  serverIds: Record<string, string>;
  savedGames: SavedGame[];
  crossplayKey: string | null;
  hasFactorio: boolean;
  launching: boolean;
  selectHost: (hostId: string) => void;
  selectServer: (hostId: string, serverId: string) => void;
  setCrossplay: (key: string | null) => void;
  setSaved: (host: HostView, server: ServerView, saved: boolean) => void;
  launchFactorio: (hostId: string, serverId: string) => Promise<boolean>;
  addOpen: boolean;
  /** Vorbefüllte ID, z. B. aus einem Einladungslink. */
  addDraft: string;
  formError: string | null;
  /** Fehler beim Passwort direkt am Host, je Host-ID. */
  passwordErrors: Record<string, string>;
  busy: boolean;
  error: string | null;
  start: (ownId?: string | null) => Promise<boolean>;
  openAdd: (draft?: string) => void;
  closeAdd: () => void;
  addHost: (text: string, password: string) => Promise<boolean>;
  submitPassword: (hostId: string, password: string) => Promise<boolean>;
  removeHost: (id: string) => Promise<boolean>;
  dismissError: () => void;
}

export const useFriendStore = create<FriendState>()((set, get) => {
  let started = false;
  let owner: string | null = null;
  const closed = { addOpen: false, addDraft: "", formError: null };

  function remember(games: SavedGame[]) {
    set({ savedGames: games, crossplayKey: null });
    if (owner && !writeSavedGames(owner, games)) {
      set({ error: "GameTunnel konnte sich die Änderung nur bis zum nächsten Start merken." });
    }
  }

  function receiveStatus(status: FriendStatus) {
    const state = get();
    const known = state.addOpen && status.hosts.find((host) => host.id === state.addDraft);
    const host = selectedHost(status.hosts, known ? known.id : state.hostId);
    const serverIds = Object.fromEntries(
      status.hosts.flatMap((h) => {
        const id = selectedServer(h.servers, state.serverIds[h.id] ?? preferredServer(h, state.savedGames))?.id;
        return id ? [[h.id, id]] : [];
      }),
    );
    // Beim Start den ersten erreichbaren Freund wählen. Beim Eingeben und Kopieren nie umschalten.
    const keep = host && (known || state.hostId === host.id || host.state.kind === "online" || host.state.kind === "needs_password");
    const invitations = pendingInvites(status, state.status, state.invitations);
    set({ status, invitations, serverIds, hostId: keep ? host.id : null, ...(known && { ...closed, crossplayKey: null }) });
  }

  return {
    status: null,
    invitations: [],
    acknowledge: ({ hostId, inviteId }) =>
      set({
        invitations: get().invitations.filter((entry) => entry.hostId !== hostId || entry.inviteId !== inviteId),
      }),
    ...closed,
    hostId: null,
    serverIds: {},
    savedGames: [],
    crossplayKey: null,
    hasFactorio: false,
    launching: false,
    passwordErrors: {},
    busy: false,
    error: null,

    start: async (ownId) => {
      if (started) return true;
      started = true;
      owner = ownId ?? null;
      if (owner) set({ savedGames: readSavedGames(owner) });
      await onFriendStatus(receiveStatus);
      void factorioAvailable().then(([available]) => set({ hasFactorio: available === true }));
      const [status, error] = await getFriendStatus();
      if (status) {
        if (!get().status) receiveStatus(status);
      } else set({ error: error.message });
      return status !== null;
    },

    selectHost: (hostId) => set({ hostId, crossplayKey: null }),
    selectServer: (hostId, serverId) => set({ hostId, serverIds: { ...get().serverIds, [hostId]: serverId }, crossplayKey: null }),
    setCrossplay: (crossplayKey) => set({ crossplayKey }),
    setSaved: (host, server, saved) => {
      const rest = get().savedGames.filter((game) => game.hostId !== host.id || game.serverId !== server.id);
      const game = { hostId: host.id, serverId: server.id, target: target(host, server) };
      remember(saved ? [game, ...rest] : rest);
    },
    launchFactorio: async (hostId, serverId) => {
      if (get().launching || !get().hasFactorio) return false;
      set({ launching: true });
      const [, error] = await startFactorio(hostId, serverId);
      set({ launching: false, error: error?.message ?? null });
      return !error;
    },

    openAdd: (draft = "") => {
      if (draft && get().status?.hosts.some((host) => host.id === draft)) {
        set({ ...closed, hostId: draft, crossplayKey: null });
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
      else set({ ...closed, busy: false, hostId, crossplayKey: null });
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
      else if (get().savedGames.some((game) => game.hostId === id)) remember(get().savedGames.filter((game) => game.hostId !== id));
      return !error;
    },

    dismissError: () => set({ error: null }),
  };
});
