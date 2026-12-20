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
  addServer: (server: NewServer) => Promise<boolean>;
  removeServer: (id: string) => Promise<boolean>;
  removeFriend: (id: string) => Promise<boolean>;
  detect: () => Promise<boolean>;
  copyInvite: () => Promise<boolean>;
  dismissError: () => void;
}

const INVITE_COPIED_MS = 1500;

export const useHostStore = create<HostState>()((set, get) => {
  let started = false;
  let inviteTimer: ReturnType<typeof setTimeout> | undefined;

  /** Führt einen Befehl aus und legt einen Fehler in `error`. */
  async function run(action: () => Promise<[unknown, { message: string } | null]>) {
    const [, error] = await action();
    if (error) set({ error: error.message });
    return !error;
  }

  /** Wie `run`, aber für Formulare: Fehler in `formError`, Dialog zu bei Erfolg. */
  async function submit(action: () => Promise<[unknown, { message: string } | null]>) {
    set({ busy: true, formError: null });
    const [, error] = await action();
    set({ busy: false, formError: error?.message ?? null, dialog: error ? get().dialog : null });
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
      await onHostStatus((status) => set({ status }));
      const [status, error] = await getHostStatus();
      set(status ? { status } : { error: error.message });
      void get().detect();
      return status !== null;
    },

    setEnabled: (enabled) => run(() => setHostingEnabled(enabled)),

    openDialog: (dialog) => {
      set({ dialog, addStep: "pick", formError: null });
      if (dialog === "add-server") void get().detect();
    },

    closeDialog: () => set({ dialog: null, formError: null }),

    setAddStep: (addStep) => set({ addStep, formError: null }),

    savePassword: (password) => submit(() => setHostPassword(password)),

    addServer: async (server) => {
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
      const [detected] = await detectServers();
      if (detected) set({ detected });
      return detected !== null;
    },

    copyInvite: async () => {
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
