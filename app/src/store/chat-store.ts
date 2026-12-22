// Der Store hält nur die offene Unterhaltung. Der Dienst verwaltet den Verlauf auf diesem PC.
import { create } from "zustand";

import {
  chatClear,
  chatDelete,
  chatLock,
  chatProtect,
  chatSend,
  chatStatus,
  chatUnlock,
  onChatChanged,
  type ChatChanged,
  type ChatView,
} from "../requests/chat";
import type { Result } from "../requests/client";

type Contact = { id: string; name: string };
type Action = (id: string) => Promise<Result<ChatView>>;
// Browser prüfen das gesamte Feld in Unicode-Zeichen, die Befehle verwenden dieselbe Regel.
export const PASSWORD_PATTERN = String.raw`(?=[\s\S]*\S)[\s\S]{12,256}`;
const validPassword = new RegExp(`^${PASSWORD_PATTERN}$`, "u");

interface ChatState {
  peer: Contact | null;
  unread: string[];
  view: ChatView | null;
  draft: string;
  busy: boolean;
  editing: boolean;
  setup: boolean;
  error: string | null;
  start: () => Promise<boolean>;
  open: (peer: Contact) => Promise<boolean>;
  close: () => void;
  refresh: () => Promise<boolean>;
  setDraft: (draft: string) => void;
  setEditing: (value: boolean) => void;
  setSetup: (value: boolean) => void;
  protect: (password: string, repeat: string) => Promise<boolean>;
  unlock: (password: string) => Promise<boolean>;
  lock: () => Promise<boolean>;
  send: () => Promise<boolean>;
  remove: (confirm: () => Promise<boolean>, messageId?: string) => Promise<boolean>;
}

export const useChatStore = create<ChatState>()((set, get) => {
  const closed = { peer: null, view: null, draft: "", busy: false, editing: false, setup: false, error: null };
  let started = false;
  let revision = 0;
  let changedDuringAction = false;

  function show(view: ChatView) {
    const { unread, peer, editing, setup } = get();
    if (view.protection === "locked") {
      set({ view: { ...view, messages: [] }, editing: false, draft: "", setup: false });
      return;
    }
    set({
      view,
      setup: setup && view.protection === "plain",
      editing: editing && !!view.messages.length,
      unread: unread.filter((id) => id !== peer?.id),
    });
  }

  async function refresh(keepError = false) {
    const { peer, busy } = get();
    if (!peer || busy) return false;
    const current = ++revision;
    const [view, error] = await chatStatus(peer.id);
    // Ein alter Lesevorgang darf nach dem Löschen oder Kontaktwechsel nichts zurückholen.
    if (revision !== current) return false;
    if (error) {
      set({ view: null, error: keepError ? (get().error ?? error.message) : error.message, draft: "", editing: false, setup: false });
      return false;
    }
    if (!get().view && !keepError) set({ error: null });
    show(view);
    return true;
  }

  function changed({ id, incoming }: ChatChanged) {
    const { unread, peer, busy } = get();
    if (peer?.id !== id) {
      if (incoming && !unread.includes(id)) set({ unread: [...unread, id] });
    } else if (busy) {
      changedDuringAction = true;
    } else {
      void refresh();
    }
  }

  async function run(action: Action, secret?: string) {
    const { peer, busy } = get();
    if (!peer || busy) return false;
    const current = ++revision;
    changedDuringAction = false;
    set({ busy: true, error: null });
    const [view, error] = await action(peer.id);
    if (current !== revision) return false;
    if (view) show(view);
    const message =
      secret && error && (error.kind === "ipc" || error.message.includes(secret))
        ? "Der Passwortschutz konnte nicht aktualisiert werden. Versuche es erneut."
        : (error?.message ?? null);
    set({ busy: false, error: message });
    // Nach einer unterbrochenen Umstellung kann der Dienst schon gesperrt sein.
    if (changedDuringAction || (error && (secret || action === chatLock))) await refresh(!!error);
    return !error;
  }

  return {
    ...closed,
    unread: [],
    start: async () => {
      if (started) return true;
      started = true;
      await onChatChanged(changed);
      return true;
    },
    open: async (peer) => {
      set({ ...closed, peer });
      return refresh();
    },
    close: () => {
      ++revision;
      set(closed);
    },
    refresh,
    setDraft: (draft) => {
      const { view } = get();
      if (view && view.protection !== "locked") set({ draft, error: null });
    },
    setEditing: (editing) => set({ editing, error: null }),
    setSetup: (setup) => {
      if (!get().busy && get().view?.protection === "plain") set({ setup, editing: false, error: null });
    },
    protect: async (password, repeat) => {
      if (!get().setup || get().view?.protection !== "plain" || get().busy) return false;
      if (!validPassword.test(password)) {
        set({ error: "Wähle 12 bis 256 Zeichen und verwende mehr als nur Leerzeichen." });
        return false;
      }
      if (password !== repeat) {
        set({ error: "Die Passwörter stimmen nicht überein. Prüfe beide Eingaben." });
        return false;
      }
      return run((id) => chatProtect(id, password), password);
    },
    unlock: async (password) => {
      if (get().view?.protection !== "locked" || get().busy) return false;
      if (!validPassword.test(password)) {
        set({ error: "Gib dein vollständiges Chat-Passwort mit 12 bis 256 Zeichen ein." });
        return false;
      }
      return run((id) => chatUnlock(id, password), password);
    },
    lock: async () => {
      if (get().busy || get().view?.protection !== "unlocked") return false;
      set({ view: null, editing: false, draft: "", setup: false });
      return run(chatLock);
    },
    send: async () => {
      const { peer, view, draft } = get();
      const text = draft.trim();
      if (view?.status !== "direct" || view.protection === "locked" || !text || get().editing || get().setup) return false;
      const ok = await run((id) => chatSend(id, text));
      if (ok && get().peer === peer && get().draft === draft) set({ draft: "" });
      return ok;
    },
    remove: async (confirm, messageId) => {
      const { peer, view, busy, error } = get();
      if (!peer || busy || view?.protection === "locked" || get().setup) return false;
      if (messageId && !view?.messages.some((message) => message.id === messageId)) return false;
      // Auch eine beschädigte und deshalb nicht lesbare Datei kann der Nutzer entfernen.
      if (view ? !view.messages.length : !error) return false;
      if (!(await confirm()) || get().peer !== peer || get().view?.protection === "locked") return false;
      if (!messageId && get().view?.messages.at(-1)?.id !== view?.messages.at(-1)?.id) {
        set({ error: "Der Verlauf hat sich geändert. Prüfe ihn vor dem Löschen noch einmal." });
        return false;
      }
      return run((id) => (messageId ? chatDelete(id, messageId) : chatClear(id)));
    },
  };
});
