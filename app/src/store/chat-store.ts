// Der Store hält nur die offene Unterhaltung. Der Dienst verwaltet den Verlauf auf diesem PC.
import { create } from "zustand";

import { chatClear, chatDelete, chatSend, chatStatus, onChatChanged, type ChatChanged, type ChatView } from "../requests/chat";
import type { Result } from "../requests/client";

type Contact = { id: string; name: string };
type Action = (id: string) => Promise<Result<ChatView>>;

interface ChatState {
  peer: Contact | null;
  unread: string[];
  view: ChatView | null;
  draft: string;
  busy: boolean;
  editing: boolean;
  error: string | null;
  start: () => Promise<boolean>;
  open: (peer: Contact) => Promise<boolean>;
  close: () => void;
  refresh: () => Promise<boolean>;
  setDraft: (draft: string) => void;
  setEditing: (value: boolean) => void;
  send: () => Promise<boolean>;
  remove: (confirm: () => Promise<boolean>, messageId?: string) => Promise<boolean>;
}

export const useChatStore = create<ChatState>()((set, get) => {
  const closed = { peer: null, view: null, draft: "", busy: false, editing: false, error: null };
  let started = false;
  let revision = 0;
  let changedDuringAction = false;

  function show(view: ChatView) {
    const { unread, peer, editing } = get();
    set({
      view,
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
      set({ view: null, error: keepError ? (get().error ?? error.message) : error.message, draft: "", editing: false });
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

  async function run(action: Action) {
    const { peer, busy } = get();
    if (!peer || busy) return false;
    const current = ++revision;
    changedDuringAction = false;
    set({ busy: true, error: null });
    const [view, error] = await action(peer.id);
    if (current !== revision) return false;
    if (view) show(view);
    set({ busy: false, error: error?.message ?? null });
    if (changedDuringAction) await refresh(!!error);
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
      if (get().view) set({ draft, error: null });
    },
    setEditing: (editing) => {
      if (get().view) set({ editing, error: null });
    },
    send: async () => {
      const { peer, view, draft } = get();
      const text = draft.trim();
      if (view?.status !== "direct" || !text || get().editing) return false;
      const ok = await run((id) => chatSend(id, text));
      if (ok && get().peer === peer && get().draft === draft) set({ draft: "" });
      return ok;
    },
    remove: async (confirm, messageId) => {
      const { peer, view, busy, error } = get();
      if (!peer || busy) return false;
      if (messageId && !view?.messages.some((message) => message.id === messageId)) return false;
      // Auch eine beschädigte und deshalb nicht lesbare Datei kann der Nutzer entfernen.
      if (view ? !view.messages.length : !error) return false;
      if (!(await confirm()) || get().peer !== peer) return false;
      if (!messageId && get().view?.messages.at(-1)?.id !== view?.messages.at(-1)?.id) {
        set({ error: "Der Verlauf hat sich geändert. Prüfe ihn vor dem Löschen noch einmal." });
        return false;
      }
      return run((id) => (messageId ? chatDelete(id, messageId) : chatClear(id)));
    },
  };
});
