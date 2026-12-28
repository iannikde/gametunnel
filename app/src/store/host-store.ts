// Zustand der Rolle „Hosten“: Status vom Kern, Dialoge, erkannte Server.
import { create } from "zustand";

import { couchPause, couchSplit, couchStart, type SplitLayout, type StreamFps, type StreamResolution } from "../requests/couch";
import { onHostStatus } from "../requests/events";
import {
  addServer,
  copyInvite,
  detectServers,
  getHostStatus,
  removeFriend,
  removeServer,
  setHostingEnabled,
  setHostPassword,
  type HostStatus,
  type NewServer,
} from "../requests/host";
import { detectWebGames, inviteToWebGame, shareWebGame, stopWebGame } from "../requests/web";
import { useFriendStore } from "./friend-store";
import { usePongStore } from "./pong-store";
import { useSelfInviteStore } from "./self-invite-store";
import { eligibleGuest, splitGuestsReady } from "./split-layout";
import { useStreamStore } from "./stream-store";

export type HostDialog = "password" | "add-server" | "friend" | { inviteTo: string } | null;
export type AddStep = "pick" | "custom" | "web" | "couch" | "window";

/** Den nächsten Schritt immer aus dem bestätigten Zustand des Dienstes ableiten. */
export function hostStep(status: HostStatus, couchLobby = false) {
  if (!status.target_ip && (status.enabled || status.target_ip_fixed)) return "network";
  if (!couchLobby && !status.servers.length && !status.web_games.length) return "game";
  if (!status.has_password) return "password";
  if (!status.target_ip) return "network";
  return status.enabled ? "invite" : "start";
}

export function canInvite(game: HostStatus["web_games"][number], friendId: string) {
  return game.couch !== "split" || !!game.split_guests?.includes(friendId);
}

export function canTestCouch(game: HostStatus["web_games"][number], selfId: string | null) {
  return !!game.couch && !!selfId && canInvite(game, selfId);
}

function canOpenCouchInvite(status: HostStatus, gameId: string) {
  const game = status.web_games.find((item) => item.id === gameId);
  return !!game?.couch && (status.enabled || canTestCouch(game, useSelfInviteStore.getState().id));
}

export function couchGuests(status: HostStatus, game: HostStatus["web_games"][number]) {
  if (!status.enabled || !game.couch) return [];
  return status.friends.filter((friend) => friend.id !== status.host_id && eligibleGuest(friend) && canInvite(game, friend.id));
}

interface HostState {
  status: HostStatus | null;
  /** Profil-IDs von Servern, die laufen, aber noch nicht eingetragen sind. */
  detected: string[];
  dialog: HostDialog;
  addStep: AddStep;
  actionFriendId: string | null;
  sentInvitation: { friendId: string; gameId: string } | null;
  webAddress: string;
  webPorts: number[] | null;
  findingWeb: boolean;
  formError: string | null;
  busy: boolean;
  couchLobby: boolean;
  error: string | null;
  inviteCopied: boolean;
  start: () => Promise<boolean>;
  setEnabled: (enabled: boolean) => Promise<boolean>;
  openDialog: (dialog: "password" | "add-server", step?: AddStep) => void;
  openFriend: (friendId: string) => void;
  openCouchInvite: (gameId: string) => void;
  closeDialog: (expected?: HostDialog) => void;
  setAddStep: (step: AddStep) => void;
  savePassword: (password: string) => Promise<boolean>;
  addServer: (server: NewServer, confirmSharing?: () => Promise<boolean>) => Promise<boolean>;
  removeServer: (id: string) => Promise<boolean>;
  setWebAddress: (address: string) => void;
  detectWeb: () => Promise<boolean>;
  shareWeb: (name: string) => Promise<boolean>;
  startCouch: (windowId: string | null, audio?: boolean, resolution?: StreamResolution, fps?: StreamFps) => Promise<string | null>;
  prepareCouch: () => void;
  cancelCouchLobby: () => void;
  startSplit: (windowId: string, layout: SplitLayout, audio: boolean, resolution?: StreamResolution, fps?: StreamFps) => Promise<boolean>;
  pauseStream: (gameId: string, paused: boolean) => Promise<boolean>;
  stopWeb: (id: string) => Promise<boolean>;
  inviteWeb: (gameId: string, selectedFriendId?: string) => Promise<boolean>;
  removeFriend: (id: string) => Promise<boolean>;
  detect: () => Promise<boolean>;
  copyInvite: () => Promise<boolean>;
  dismissError: () => void;
}

const INVITE_COPIED_MS = 3000;

export const useHostStore = create<HostState>()((set, get) => {
  let started = false;
  let detection = 0;
  let webDetection = 0;
  let inviteTimer: ReturnType<typeof setTimeout> | undefined;
  let sentTimer: ReturnType<typeof setTimeout> | undefined;

  /** Ein Vorschlag vom bisherigen Server-PC gilt am neuen Ziel nicht. */
  function applyStatus(status: HostStatus) {
    useStreamStore.getState().sync(status.web_games.find((game) => game.couch));
    const { dialog, actionFriendId, closeDialog } = get();
    const known = [...status.friends, ...(useFriendStore.getState().status?.hosts ?? [])];
    if (dialog === "friend" && !known.some((person) => person.id === actionFriendId)) closeDialog();
    if (dialog && typeof dialog === "object" && !canOpenCouchInvite(status, dialog.inviteTo)) closeDialog();
    if (get().status?.target_ip === status.target_ip) {
      set({ status });
      return;
    }
    set({ status, detected: [] });
    void get().detect();
  }

  /** Führt einen Befehl aus und legt einen Fehler in `error`. */
  async function run(action: () => Promise<[unknown, { message: string } | null]>) {
    const [, error] = await action();
    if (error) set({ error: error.message });
    return !error;
  }

  /** Eine erkannte Auswahl kann auch direkt im Reiter erfolgen. Dort Fehler sichtbar melden. */
  async function submit(action: () => Promise<[unknown, { message: string } | null]>) {
    if (get().busy) return false;
    const dialog = get().dialog;
    set({ busy: true, formError: null, error: null });
    const [, error] = await action();
    if (dialog && get().dialog === dialog) {
      set({ busy: false, formError: error?.message ?? null, dialog: error ? dialog : null });
    } else {
      set({ busy: false, error: error?.message ?? null });
    }
    return !error;
  }

  return {
    status: null,
    detected: [],
    dialog: null,
    addStep: "pick",
    actionFriendId: null,
    sentInvitation: null,
    webAddress: "",
    webPorts: null,
    findingWeb: false,
    formError: null,
    busy: false,
    couchLobby: false,
    error: null,
    inviteCopied: false,

    start: async () => {
      if (started) return true;
      started = true;
      await onHostStatus(applyStatus);
      const [status, error] = await getHostStatus();
      if (get().status) return true;
      if (status) applyStatus(status);
      else set({ error: error.message });
      return status !== null;
    },

    setEnabled: async (enabled) => {
      const { status, busy, couchLobby } = get();
      if (busy || (enabled && (!status || hostStep(status, couchLobby) !== "start"))) return false;
      set({ busy: true, inviteCopied: false });
      const ok = await run(() => setHostingEnabled(enabled));
      set({ busy: false, ...(ok && !enabled && { couchLobby: false }) });
      return ok;
    },

    openDialog: (dialog, addStep = "pick") => {
      set({ dialog, addStep, formError: null, webAddress: "", webPorts: null });
      if (dialog === "add-server" && addStep === "pick") void get().detect();
    },

    openFriend: (actionFriendId) => set({ dialog: "friend", actionFriendId, formError: null }),

    openCouchInvite: (gameId) => {
      const { status, busy } = get();
      if (busy || !status || !canOpenCouchInvite(status, gameId)) return;
      set({ dialog: { inviteTo: gameId }, formError: null });
    },

    closeDialog: (expected) => {
      if (expected !== undefined && get().dialog !== expected) return;
      webDetection++;
      set({ dialog: null, formError: null, findingWeb: false });
    },

    setAddStep: (addStep) => {
      webDetection++;
      set({ addStep, formError: null, findingWeb: false });
    },

    savePassword: (password) => submit(() => setHostPassword(password)),

    addServer: async (server, confirmSharing) => {
      if (get().busy) return false;
      // Bei aktivem Hosten würde der Dienst den Server sofort für alle Freunde freigeben.
      if (get().status?.enabled && !(await confirmSharing?.())) return false;
      const ok = await submit(() => addServer(server));
      if (ok) void get().detect();
      return ok;
    },

    removeServer: async (id) => {
      const ok = await run(() => removeServer(id));
      if (ok) void get().detect();
      return ok;
    },

    // Eine Person verschwindet immer ganz, egal wer wen eingeladen hat.
    removeFriend: async (id) => {
      if (get().busy) return false;
      const joining = useFriendStore.getState();
      if (joining.status?.hosts.some((host) => host.id === id) && !(await joining.removeHost(id))) {
        get().closeDialog();
        return false;
      }
      return submit(() => removeFriend(id));
    },

    setWebAddress: (webAddress) => set({ webAddress, formError: null }),

    detectWeb: async () => {
      const current = ++webDetection;
      set({ findingWeb: true, webPorts: null, formError: null });
      const [webPorts, error] = await detectWebGames();
      if (current !== webDetection) return false;
      set({ findingWeb: false, webPorts, formError: error?.message ?? null });
      return !error;
    },

    shareWeb: (name) => submit(() => shareWebGame(name.trim() || "Browser-Spiel", get().webAddress.trim())),

    prepareCouch: () => {
      const { status, busy } = get();
      if (!status || busy) return;
      set({ couchLobby: true, dialog: hostStep(status, true) === "password" ? "password" : null, formError: null });
    },
    cancelCouchLobby: () => set({ couchLobby: false }),

    startSplit: async (windowId, layout, audio, resolution = "p1080", fps = "30") => {
      const { status, dialog, addStep } = get();
      if (
        dialog !== "add-server" ||
        addStep !== "window" ||
        !status ||
        !splitGuestsReady(status, layout.guests, useSelfInviteStore.getState().id)
      )
        return false;
      if (status.web_games.some((game) => game.couch)) return false;
      return submit(() => couchSplit(windowId, layout, audio, resolution, fps));
    },

    startCouch: async (windowId, audio = false, resolution = "p1080", fps = "30") => {
      if (windowId === null && !usePongStore.getState().enabled) return null;
      const { status, dialog, addStep } = get();
      if (!status || dialog !== "add-server" || addStep !== (windowId === null ? "couch" : "window")) return null;
      if (status.web_games.some((game) => game.couch)) return null;
      const ok = await submit(() => couchStart(windowId, !!windowId && audio, resolution, fps));
      if (!ok) return null;
      // Das Ereignis kann erst nach der Antwort eintreffen. Zum Öffnen braucht der Host die neue Spiel-ID.
      const current = get().status;
      if (!current?.web_games.some((game) => game.couch)) {
        const [latest] = await getHostStatus();
        if (latest && get().status === current) applyStatus(latest);
      }
      return get().status?.web_games.find((game) => game.couch === (windowId === null ? "pong" : "window"))?.id ?? null;
    },

    pauseStream: async (gameId, paused) => {
      const { status, dialog } = get();
      const game = status?.web_games.find((item) => item.id === gameId);
      if (dialog || !game?.couch || !!game.paused === paused) return false;
      return submit(() => couchPause(gameId, paused));
    },

    stopWeb: (id) => run(() => stopWebGame(id)),

    inviteWeb: async (gameId, selectedFriendId) => {
      const { actionFriendId, status, dialog } = get();
      if (!status?.enabled) return false;
      const game = status.web_games.find((item) => item.id === gameId);
      if (!game) return false;
      // Entweder steht der Freund fest oder die konkrete Couch-Koop-Runde.
      const fromGame = typeof dialog === "object" && dialog?.inviteTo === gameId && !!game.couch;
      if (selectedFriendId === undefined ? dialog !== "friend" : !fromGame) return false;
      const friendId = selectedFriendId ?? actionFriendId;
      const friend = status.friends.find((item) => item.id === friendId);
      if (!friend || friend.id === status.host_id || !eligibleGuest(friend) || !canInvite(game, friend.id)) return false;
      const ok = await submit(() => inviteToWebGame(friend.id, gameId));
      if (ok) {
        clearTimeout(sentTimer);
        set({ sentInvitation: { friendId: friend.id, gameId } });
        sentTimer = setTimeout(() => set({ sentInvitation: null }), INVITE_COPIED_MS);
      }
      return ok;
    },

    detect: async () => {
      const current = ++detection;
      const [detected] = await detectServers();
      if (current !== detection) return false;
      set({ detected: detected ?? [] });
      return detected !== null;
    },

    copyInvite: async () => {
      const { status, busy } = get();
      if (busy || !status || hostStep(status, get().couchLobby) !== "invite") return false;
      const ok = await run(copyInvite);
      if (ok) {
        clearTimeout(inviteTimer);
        set({ inviteCopied: true });
        inviteTimer = setTimeout(() => set({ inviteCopied: false }), INVITE_COPIED_MS);
      }
      return ok;
    },

    dismissError: () => set({ error: null }),
  };
});
