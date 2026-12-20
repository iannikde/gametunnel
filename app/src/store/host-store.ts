// Zustand der Rolle „Hosten“: Status vom Kern, Dialoge, erkannte Server.
import { create } from "zustand";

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

export type HostDialog = "password" | "add-server" | null;
export type AddStep = "pick" | "custom";

/** Den nächsten Schritt immer aus dem bestätigten Zustand des Dienstes ableiten. */
export function hostStep(status: HostStatus) {
  if (!status.target_ip && (status.enabled || status.target_ip_fixed)) return "network";
  if (status.servers.length === 0) return "game";
  if (!status.has_password) return "password";
  if (!status.target_ip) return "network";
  return status.enabled ? "invite" : "start";
}

interface HostState {
  status: HostStatus | null;
  /** Profil-IDs von Servern, die laufen, aber noch nicht eingetragen sind. */
  detected: string[];
  dialog: HostDialog;
  addStep: AddStep;
  formError: string | null;
  busy: boolean;
  error: string | null;
  inviteCopied: boolean;
  start: () => Promise<boolean>;
  setEnabled: (enabled: boolean) => Promise<boolean>;
  openDialog: (dialog: Exclude<HostDialog, null>) => void;
  closeDialog: () => void;
  setAddStep: (step: AddStep) => void;
  savePassword: (password: string) => Promise<boolean>;
  addServer: (server: NewServer, confirmSharing?: () => Promise<boolean>) => Promise<boolean>;
  removeServer: (id: string) => Promise<boolean>;
  removeFriend: (id: string) => Promise<boolean>;
  detect: () => Promise<boolean>;
  copyInvite: () => Promise<boolean>;
  dismissError: () => void;
}

const INVITE_COPIED_MS = 3000;

export const useHostStore = create<HostState>()((set, get) => {
  let started = false;
  let detection = 0;
  let inviteTimer: ReturnType<typeof setTimeout> | undefined;

  /** Ein Vorschlag vom bisherigen Server-PC gilt am neuen Ziel nicht. */
  function applyStatus(status: HostStatus) {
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
    formError: null,
    busy: false,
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
      const { status, busy } = get();
      if (busy || (enabled && (!status || hostStep(status) !== "start"))) return false;
      set({ busy: true, inviteCopied: false });
      const ok = await run(() => setHostingEnabled(enabled));
      set({ busy: false });
      return ok;
    },

    openDialog: (dialog) => {
      set({ dialog, addStep: "pick", formError: null });
      if (dialog === "add-server") void get().detect();
    },

    closeDialog: () => set({ dialog: null, formError: null }),

    setAddStep: (addStep) => set({ addStep, formError: null }),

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

    removeFriend: (id) => run(() => removeFriend(id)),

    detect: async () => {
      const current = ++detection;
      const [detected] = await detectServers();
      if (current !== detection) return false;
      set({ detected: detected ?? [] });
      return detected !== null;
    },

    copyInvite: async () => {
      const { status, busy } = get();
      if (busy || !status || hostStep(status) !== "invite") return false;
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
