import { beforeEach, describe, expect, it, vi } from "vitest";

import * as friend from "../requests/friend";
import { useFriendStore } from "./friend-store";

vi.mock("../requests/friend", () => ({
  addHost: vi.fn(),
  getFriendStatus: vi.fn(),
  removeHost: vi.fn(),
}));

describe("friend-store", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useFriendStore.setState({ addOpen: false, addDraft: "", formError: null, passwordErrors: {}, busy: false, error: null });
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
