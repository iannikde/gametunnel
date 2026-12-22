import { beforeEach, describe, expect, it, vi } from "vitest";

import * as chat from "../requests/chat";
import type { Result } from "../requests/client";
import { useChatStore } from "./chat-store";

vi.mock("../requests/chat", () => ({
  chatStatus: vi.fn(),
  chatLock: vi.fn(),
  chatProtect: vi.fn(),
  chatUnlock: vi.fn(),
  chatSend: vi.fn(),
  chatDelete: vi.fn(),
  chatClear: vi.fn(),
  onChatChanged: vi.fn(),
}));

const max = { id: "a", name: "Max" };
const lena = { id: "b", name: "Lena" };
const message = { id: "m1", mine: true, text: "Hallo!", timestamp: 1000 };
const online: chat.ChatView = { status: "direct", protection: "plain", messages: [message] };
const offline: chat.ChatView = { status: "offline", protection: "plain", messages: [message] };
const locked: chat.ChatView = { status: "direct", protection: "locked", messages: [] };
const unlocked: chat.ChatView = { ...online, protection: "unlocked" };
const cleared: chat.ChatView = { ...offline, messages: [] };
const state = useChatStore.getState;

function pendingRead() {
  let resolve!: (value: Result<chat.ChatView>) => void;
  const promise = new Promise<Result<chat.ChatView>>((finish) => {
    resolve = finish;
  });
  return { promise, resolve };
}

describe("Chat pro Kontakt", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    state().close();
    useChatStore.setState(useChatStore.getInitialState(), true);
    vi.mocked(chat.chatStatus).mockResolvedValue([online, null]);
  });

  it("abonniert einmal, lädt nur offene Chats und zeigt andere als ungelesen", async () => {
    await state().start();
    await state().start();
    expect(chat.onChatChanged).toHaveBeenCalledOnce();
    const changed = vi.mocked(chat.onChatChanged).mock.calls[0]![0];
    changed({ id: max.id, incoming: false });
    changed({ id: lena.id, incoming: true });
    changed({ id: lena.id, incoming: true });
    expect(state().unread).toEqual([lena.id]);
    expect(chat.chatStatus).not.toHaveBeenCalled();
    await state().open(lena);
    expect(state().unread).toEqual([]);
    vi.mocked(chat.chatStatus).mockResolvedValueOnce([offline, null]);
    changed({ id: lena.id, incoming: false });
    await vi.waitFor(() => expect(state().view).toEqual(offline));
    expect(chat.chatStatus).toHaveBeenLastCalledWith(lena.id);
  });

  it.each(["offline", "relay", "unsupported"] as const)("zeigt bei %s den Verlauf und schickt nichts", async (status) => {
    vi.mocked(chat.chatStatus).mockResolvedValue([{ ...online, status }, null]);
    await state().open(max);
    expect(state().view?.messages).toEqual([message]);
    state().setDraft("Hallo!");
    expect(await state().send()).toBe(false);
    expect(chat.chatSend).not.toHaveBeenCalled();
  });

  it("verhindert doppeltes Senden und erhält einen inzwischen geänderten Entwurf", async () => {
    await state().open(max);
    state().setDraft("   ");
    expect(await state().send()).toBe(false);
    vi.mocked(chat.chatSend).mockResolvedValue([online, null]);
    state().setDraft(" Hallo! ");
    const sent = state().send();
    const duplicate = state().send();
    state().setDraft("Nächste Runde?");
    expect(await sent).toBe(true);
    expect(await duplicate).toBe(false);
    expect(chat.chatSend).toHaveBeenCalledExactlyOnceWith(max.id, "Hallo!");
    expect(state().draft).toBe("Nächste Runde?");
    expect(await state().send()).toBe(true);
    expect(state().draft).toBe("");
  });

  it("behält ungesendeten Text bei einem Fehler nur im geöffneten Chat", async () => {
    vi.mocked(chat.chatSend).mockResolvedValue([null, { kind: "failed", message: "Verbindung getrennt" }]);
    await state().open(max);
    state().setDraft("Nicht angekommen");
    expect(await state().send()).toBe(false);
    expect(state()).toMatchObject({ error: "Verbindung getrennt", draft: "Nicht angekommen", busy: false });
    state().close();
    expect(state()).toMatchObject({ view: null, draft: "", peer: null, error: null });
  });

  it("ordnet überholte Lesevorgänge nach einem Kontaktwechsel keiner anderen Person zu", async () => {
    const old = pendingRead();
    vi.mocked(chat.chatStatus).mockReturnValueOnce(old.promise).mockResolvedValueOnce([cleared, null]);
    const opened = state().open(max);
    await state().open(lena);
    old.resolve([online, null]);
    expect(await opened).toBe(false);
    expect(state().view).toEqual(cleared);
  });

  it("löscht offline nach Bestätigung und blockiert die Rückkehr überholter Inhalte", async () => {
    vi.mocked(chat.chatStatus).mockResolvedValue([offline, null]);
    vi.mocked(chat.chatDelete).mockResolvedValue([cleared, null]);
    await state().open(max);
    state().setEditing(true);
    expect(await state().remove(async () => false, message.id)).toBe(false);
    expect(chat.chatDelete).not.toHaveBeenCalled();
    const old = pendingRead();
    vi.mocked(chat.chatStatus).mockReturnValueOnce(old.promise);
    const loading = state().refresh();
    expect(await state().remove(async () => true, message.id)).toBe(true);
    old.resolve([offline, null]);
    expect(await loading).toBe(false);
    expect(chat.chatDelete).toHaveBeenCalledExactlyOnceWith(max.id, message.id);
    expect(state()).toMatchObject({ view: cleared, editing: false });
  });

  it("löscht den Verlauf nur für die Person aus der Bestätigung", async () => {
    vi.mocked(chat.chatClear).mockResolvedValue([cleared, null]);
    await state().open(max);
    const removal = state().remove(async () => true);
    await state().open(lena);
    expect(await removal).toBe(false);
    expect(chat.chatClear).not.toHaveBeenCalled();
    expect(await state().remove(async () => true)).toBe(true);
    expect(chat.chatClear).toHaveBeenCalledExactlyOnceWith(lena.id);
    expect(state().view).toEqual(cleared);
  });

  it("lässt eine beschädigte Datei nur nach Bestätigung löschen", async () => {
    vi.mocked(chat.chatStatus).mockResolvedValue([null, { kind: "failed", message: "Verlauf nicht lesbar" }]);
    vi.mocked(chat.chatClear).mockResolvedValue([cleared, null]);
    expect(await state().open(max)).toBe(false);
    expect(await state().remove(async () => false)).toBe(false);
    expect(chat.chatClear).not.toHaveBeenCalled();
    expect(await state().remove(async () => true)).toBe(true);
    expect(state().view).toEqual(cleared);
  });

  it("bewahrt eine während der Löschfrage angekommene Nachricht", async () => {
    await state().open(max);
    const updated = { ...online, messages: [message, { ...message, id: "m2", mine: false }] };
    vi.mocked(chat.chatStatus).mockResolvedValueOnce([updated, null]);
    expect(await state().remove(state().refresh)).toBe(false);
    expect(chat.chatClear).not.toHaveBeenCalled();
    expect(state().view).toEqual(updated);
    expect(state().error).toMatch(/geändert/);
  });

  it("prüft Bestätigung und Unicode-Länge ohne das Passwort zu kürzen oder im Zustand abzulegen", async () => {
    vi.mocked(chat.chatProtect).mockResolvedValue([unlocked, null]);
    await state().open(max);
    state().setSetup(true);
    for (const invalid of ["🔐".repeat(11), " ".repeat(20), "a".repeat(257)]) {
      expect(await state().protect(invalid, invalid)).toBe(false);
    }
    const secret = " " + "🔐".repeat(10) + " ";
    expect(await state().protect(secret, secret.trim())).toBe(false);
    expect(chat.chatProtect).not.toHaveBeenCalled();
    const save = state().protect(secret, secret);
    expect(JSON.stringify(state())).not.toContain(secret);
    expect(await save).toBe(true);
    expect(chat.chatProtect).toHaveBeenCalledExactlyOnceWith(max.id, secret);
    expect(state()).toMatchObject({ setup: false, view: unlocked });
    expect(JSON.stringify(state())).not.toContain(secret);
    state().setSetup(true);
    expect(state().setup).toBe(false);
  });

  it("entfernt bei der Sperre auch Entwürfe und lässt ältere Lesevorgänge keine Texte zurückholen", async () => {
    vi.mocked(chat.chatStatus).mockResolvedValue([unlocked, null]);
    vi.mocked(chat.chatLock).mockResolvedValue([locked, null]);
    await state().open(max);
    state().setDraft("Geheim");
    const old = pendingRead();
    vi.mocked(chat.chatStatus).mockReturnValueOnce(old.promise);
    const loaded = state().refresh();
    const request = state().lock();
    expect(state()).toMatchObject({ view: null, draft: "" });
    expect(await request).toBe(true);
    old.resolve([unlocked, null]);
    expect(await loaded).toBe(false);
    state().setDraft("Ignorieren");
    expect(await state().send()).toBe(false);
    expect(await state().remove(async () => true)).toBe(false);
    expect(chat.chatSend).not.toHaveBeenCalled();
    expect(state()).toMatchObject({ view: locked, draft: "" });
  });

  it("übernimmt nach abgebrochener Verschlüsselung die Sperre und behält die Fehlermeldung", async () => {
    await state().open(lena);
    state().setSetup(true);
    const secret = "🔒".repeat(256);
    vi.mocked(chat.chatProtect).mockResolvedValue([null, { kind: "failed", message: "Speicher voll" }]);
    vi.mocked(chat.chatStatus).mockResolvedValue([locked, null]);
    expect(await state().protect(secret, secret)).toBe(false);
    expect(state()).toMatchObject({ error: "Speicher voll", setup: false, view: locked });
    vi.mocked(chat.chatUnlock).mockResolvedValue([unlocked, null]);
    expect(await state().unlock(secret)).toBe(true);
    expect(state()).toMatchObject({ view: unlocked, error: null });
  });

  it("fragt nach einem Sperrfehler den echten Zustand ab und verliert den Hinweis nicht", async () => {
    vi.mocked(chat.chatStatus).mockResolvedValue([unlocked, null]);
    await state().open(lena);
    state().setDraft("Entwurf");
    vi.mocked(chat.chatLock).mockResolvedValueOnce([null, { kind: "failed", message: "Verbindung gestört" }]);
    vi.mocked(chat.chatStatus).mockResolvedValueOnce([locked, null]);
    expect(await state().lock()).toBe(false);
    expect(state()).toMatchObject({ view: locked, draft: "", error: "Verbindung gestört" });
  });

  it("zeigt keine Kennwörter aus IPC-Fehlern und verwirft die Antwort nach dem Schließen", async () => {
    vi.mocked(chat.chatStatus).mockResolvedValue([locked, null]);
    await state().open(lena);
    const secret = "  mit Leerzeichen  ";
    vi.mocked(chat.chatUnlock).mockResolvedValueOnce([null, { kind: "ipc", message: secret }]);
    expect(await state().unlock(secret)).toBe(false);
    expect(JSON.stringify(state())).not.toContain(secret);
    const pending = pendingRead();
    vi.mocked(chat.chatUnlock).mockReturnValueOnce(pending.promise);
    const opening = state().unlock(secret);
    state().close();
    pending.resolve([unlocked, null]);
    expect(await opening).toBe(false);
    expect(state()).toMatchObject({ view: null, peer: null, draft: "" });
  });
});
