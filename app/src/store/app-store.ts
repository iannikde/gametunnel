// App-weiter Zustand: Infos, Spielprofile, Reiter, Einstellungen, Kopier-Rückmeldung.
import { create } from "zustand";

import { copyText, getAppInfo, getProfiles, openConfigDir, setName, takeInvite, type AppInfo, type GameProfile } from "../requests/app";
import { onInvite } from "../requests/events";
import { setTargetIp } from "../requests/host";
import { useDisplayStore } from "./display-store";
import { useFriendStore } from "./friend-store";
import { usePongStore } from "./pong-store";
import { useSelfInviteStore } from "./self-invite-store";
import { useStreamStore } from "./stream-store";
import { useUpdateStore } from "./update-store";

export type Tab = "host" | "join";

/** So lange zeigt ein Kopieren-Knopf das Häkchen. */
const COPIED_MS = 1500;

interface AppState {
  status: "loading" | "ready" | "failed";
  info: AppInfo | null;
  profiles: GameProfile[];
  tab: Tab;
  settingsOpen: boolean;
  settingsError: string | null;
  /** Schlüssel des zuletzt kopierten Elements, z. B. "invite" oder eine Server-ID. */
  copied: string | null;
  error: string | null;
  start: () => Promise<boolean>;
  setTab: (tab: Tab) => void;
  preferJoining: () => void;
  setSettingsOpen: (open: boolean) => void;
  saveSettings: (name: string, targetIp: string) => Promise<boolean>;
  openConfigDir: () => Promise<boolean>;
  copy: (key: string, text: string) => Promise<boolean>;
  markCopied: (key: string) => void;
  dismissError: () => void;
}

export const useAppStore = create<AppState>()((set, get) => {
  let started = false;
  let tabChosen = false;
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  let pendingInvite: string | null = null;

  // Ein neuer Link darf die Rückfrage zum Update und den Neustart nicht überdecken.
  function showPendingInvite() {
    if (!pendingInvite) return;
    const { phase } = useUpdateStore.getState();
    if (phase === "confirming" || phase === "installing") return;
    const hostId = pendingInvite;
    pendingInvite = null;
    get().setTab("join");
    useFriendStore.getState().openAdd(hostId);
  }

  async function receiveInvite() {
    const [hostId] = await takeInvite();
    if (!hostId) return;
    pendingInvite = hostId;
    showPendingInvite();
  }

  return {
    status: "loading",
    info: null,
    profiles: [],
    tab: "host",
    settingsOpen: false,
    settingsError: null,
    copied: null,
    error: null,

    start: async () => {
      if (started) return get().status === "ready";
      started = true;
      const [[info, infoError], [profiles]] = await Promise.all([getAppInfo(), getProfiles()]);
      if (!info) {
        set({ status: "failed", error: infoError?.message ?? "GameTunnel antwortet nicht." });
        return false;
      }
      set({ status: "ready", info, profiles: profiles ?? [] });
      if (info.start_error) return false;
      void useDisplayStore.getState().load();
      void usePongStore.getState().load();
      void useSelfInviteStore.getState().load();
      void useStreamStore.getState().load();
      useUpdateStore.subscribe(showPendingInvite);
      await onInvite(() => void receiveInvite());
      await receiveInvite();
      return true;
    },

    setTab: (tab) => {
      tabChosen = true;
      set({ tab });
    },

    preferJoining: () => {
      if (!tabChosen && useFriendStore.getState().status?.hosts.length) set({ tab: "join" });
    },

    setSettingsOpen: (open) => set({ settingsOpen: open, settingsError: null }),

    saveSettings: async (name, targetIp) => {
      const [, nameError] = await setName(name.trim());
      if (nameError) {
        set({ settingsError: nameError.message });
        return false;
      }
      const [, ipError] = await setTargetIp(targetIp.trim() || null);
      if (ipError) {
        set({ settingsError: ipError.message });
        return false;
      }
      set({ settingsOpen: false, settingsError: null });
      return true;
    },

    openConfigDir: async () => {
      const [, error] = await openConfigDir();
      if (error) set({ settingsError: error.message });
      return !error;
    },

    copy: async (key, text) => {
      const [, error] = await copyText(text);
      if (error) {
        set({ error: error.message });
        return false;
      }
      get().markCopied(key);
      return true;
    },

    markCopied: (key) => {
      clearTimeout(copiedTimer);
      set({ copied: key });
      copiedTimer = setTimeout(() => set({ copied: null }), COPIED_MS);
    },

    dismissError: () => set({ error: null }),
  };
});
