import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { onFriendStatus } from "../requests/events";
import * as friend from "../requests/friend";
import { readSavedGames, writeSavedGames } from "../requests/saved-games";
import { useFriendStore } from "./friend-store";

vi.mock("../requests/events", () => ({ onFriendStatus: vi.fn() }));
vi.mock("../requests/friend", () => ({
  factorioAvailable: vi.fn(async () => [false, null]),
  addHost: vi.fn(),
  getFriendStatus: vi.fn(),
  removeHost: vi.fn(),
}));

describe("friend-store", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useFriendStore.setState(useFriendStore.getInitialState());
  });
  afterEach(() => vi.unstubAllGlobals());

  it("bevorzugt beim Start den zuletzt gemerkten freien Server und respektiert die manuelle Wahl", async () => {
    const data = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      getItem: (key: string) => data.get(key),
      setItem: (key: string, value: string) => data.set(key, value),
      removeItem: (key: string) => data.delete(key),
    });
    const first: friend.ServerView = {
      id: "s1",
      name: "Fabrik",
      profile_id: "satisfactory",
      address: "127.0.0.2:7777",
      ports: [{ protocol: "udp", port: 7777 }],
      status: "online",
      hint: "",
      conflicts: [],
    };
    const last: friend.ServerView = {
      ...first,
      id: "s2",
      name: "Insel",
      profile_id: "minecraft",
      address: "127.0.0.2:25565",
      ports: [{ protocol: "tcp", port: 25565 }],
    };
    const host: friend.HostView = {
      id: "h1",
      name: "Max",
      loopback: "127.0.0.2",
      loopback_fallback: false,
      app_version: null,
      web_invites: [],
      state: { kind: "online" },
      servers: [first, last],
      path: null,
    };
    const status = { name: "Alex", hosts: [host] };
    const store = useFriendStore.getState();
    store.setSaved(host, first, true);
    store.setSaved(host, last, true);
    writeSavedGames("alex", useFriendStore.getState().savedGames);
    expect(readSavedGames("jemand-anders")).toEqual([]);
    useFriendStore.setState({ savedGames: [] });
    vi.mocked(friend.getFriendStatus).mockResolvedValue([status, null]);
    await store.start("alex");
    const emit = vi.mocked(onFriendStatus).mock.calls[0]![0];
    expect(useFriendStore.getState().serverIds.h1).toBe("s2");
    store.selectServer(host.id, first.id);
    emit(status);
    expect(useFriendStore.getState().serverIds.h1).toBe("s1");
    for (const unavailable of [
      { ...last, conflicts: ["belegt"] },
      { ...last, status: "offline" as const },
    ]) {
      emit({ ...status, hosts: [] });
      emit({ ...status, hosts: [{ ...host, servers: [first, unavailable] }] });
      expect(useFriendStore.getState().serverIds.h1).toBe("s1");
    }
    store.setSaved(host, last, false);
    expect(readSavedGames("alex")).toMatchObject([{ serverId: "s1" }]);
    vi.mocked(friend.removeHost).mockResolvedValueOnce([null, { kind: "failed", message: "Fehler" }]);
    await store.removeHost("h1");
    expect(readSavedGames("alex")).toHaveLength(1);
    vi.mocked(friend.removeHost).mockResolvedValueOnce([null, null]);
    await store.removeHost("h1");
    expect(data.size).toBe(0);
  });

  it("startet bei beschädigtem oder gesperrtem Speicher mit der normalen Einrichtung", () => {
    for (const item of ["{", "null", "[null,{},42]"]) {
      vi.stubGlobal("localStorage", { getItem: () => item });
      expect(readSavedGames("alex")).toEqual([]);
    }
    vi.stubGlobal("localStorage", undefined);
    expect(readSavedGames("alex")).toEqual([]);
    expect(writeSavedGames("alex", [])).toBe(false);
  });

  it("öffnet den Dialog mit der ID aus der Einladung", () => {
    useFriendStore.getState().openAdd("abc");
    expect(useFriendStore.getState()).toMatchObject({ addOpen: true, addDraft: "abc" });
  });

  it("schließt den Dialog nach dem Hinzufügen und gibt kein leeres Passwort weiter", async () => {
    vi.mocked(friend.addHost).mockResolvedValue(["id", null]);
    useFriendStore.getState().openAdd();
    expect(await useFriendStore.getState().addHost("gametunnel://join/id", "  ")).toBe(true);
    expect(friend.addHost).toHaveBeenCalledWith("gametunnel://join/id", null);
    expect(useFriendStore.getState().addOpen).toBe(false);
  });

  it("zeigt ungültige IDs im Dialog an", async () => {
    vi.mocked(friend.addHost).mockResolvedValue([null, { kind: "invalid", message: "Keine gültige ID gefunden." }]);
    useFriendStore.getState().openAdd();
    expect(await useFriendStore.getState().addHost("hallo", "")).toBe(false);
    expect(useFriendStore.getState()).toMatchObject({ addOpen: true, formError: "Keine gültige ID gefunden." });
  });

  it("verlangt beim Nachreichen ein Passwort, ohne den Kern zu fragen", async () => {
    expect(await useFriendStore.getState().submitPassword("h1", " ")).toBe(false);
    expect(friend.addHost).not.toHaveBeenCalled();
    expect(useFriendStore.getState().passwordErrors.h1).toBeTruthy();
  });

  it("löscht den Passwort-Fehler eines Hosts nach Erfolg", async () => {
    useFriendStore.setState({ passwordErrors: { h1: "alt", h2: "bleibt" } });
    vi.mocked(friend.addHost).mockResolvedValue(["h1", null]);
    expect(await useFriendStore.getState().submitPassword("h1", "richtig")).toBe(true);
    expect(useFriendStore.getState().passwordErrors).toEqual({ h2: "bleibt" });
  });
});
