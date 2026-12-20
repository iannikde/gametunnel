import { beforeEach, describe, expect, it, vi } from "vitest";

import * as app from "../requests/app";
import * as host from "../requests/host";
import { useAppStore } from "./app-store";
import { useFriendStore } from "./friend-store";

vi.mock("../requests/app", () => ({
  copyText: vi.fn(),
  getAppInfo: vi.fn(),
  getProfiles: vi.fn(async () => [[], null]),
  openConfigDir: vi.fn(),
  setName: vi.fn(),
  takeInvite: vi.fn(),
}));
vi.mock("../requests/host", () => ({ setTargetIp: vi.fn() }));
vi.mock("../requests/events", () => ({ onInvite: vi.fn(async () => () => {}) }));

const info = { version: "0.1.0", id: "me", invite_link: "gametunnel://join/me", start_error: null };

describe("app-store", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState({ tab: "host", settingsOpen: false, settingsError: null, copied: null, error: null });
  });

  it("öffnet beim Start einen mitgegebenen Einladungslink unter „Mitspielen“", async () => {
    vi.mocked(app.getAppInfo).mockResolvedValue([info, null]);
    vi.mocked(app.takeInvite).mockResolvedValue(["host-id", null]);
    expect(await useAppStore.getState().start()).toBe(true);
    expect(useAppStore.getState().tab).toBe("join");
    expect(useFriendStore.getState()).toMatchObject({ addOpen: true, addDraft: "host-id" });
  });

  it("markiert Kopiertes kurz", async () => {
    vi.useFakeTimers();
    vi.mocked(app.copyText).mockResolvedValue([null, null]);
    await useAppStore.getState().copy("s1", "127.0.0.2:7777");
    expect(useAppStore.getState().copied).toBe("s1");
    vi.advanceTimersByTime(2000);
    expect(useAppStore.getState().copied).toBeNull();
    vi.useRealTimers();
  });

  it("bestätigt erst, wenn der Inhalt wirklich in der Zwischenablage steht", async () => {
    vi.mocked(app.copyText).mockResolvedValue([null, { kind: "failed", message: "Zwischenablage belegt" }]);
    expect(await useAppStore.getState().copy("s1-port", "7777")).toBe(false);
    expect(app.copyText).toHaveBeenCalledWith("7777");
    expect(useAppStore.getState()).toMatchObject({ copied: null, error: "Zwischenablage belegt" });
  });

  it("speichert Name und Adresse und schließt die Einstellungen", async () => {
    vi.mocked(app.setName).mockResolvedValue([null, null]);
    vi.mocked(host.setTargetIp).mockResolvedValue([null, null]);
    useAppStore.getState().setSettingsOpen(true);
    expect(await useAppStore.getState().saveSettings(" Alex ", " ")).toBe(true);
    expect(app.setName).toHaveBeenCalledWith("Alex");
    expect(host.setTargetIp).toHaveBeenCalledWith(null);
    expect(useAppStore.getState().settingsOpen).toBe(false);
  });

  it("zeigt eine ungültige Adresse in den Einstellungen an", async () => {
    vi.mocked(app.setName).mockResolvedValue([null, null]);
    vi.mocked(host.setTargetIp).mockResolvedValue([null, { kind: "invalid", message: "„x“ ist keine IP-Adresse." }]);
    useAppStore.getState().setSettingsOpen(true);
    expect(await useAppStore.getState().saveSettings("Alex", "x")).toBe(false);
    expect(useAppStore.getState()).toMatchObject({ settingsOpen: true, settingsError: "„x“ ist keine IP-Adresse." });
  });
});
