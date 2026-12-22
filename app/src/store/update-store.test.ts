import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { configureRequests, type Invoke } from "../requests/client";
import type { UpdateInfo } from "../requests/update";
import { useAppStore } from "./app-store";
import { useConfirmStore } from "./confirm-store";
import { useFriendStore } from "./friend-store";
import { useHostStore } from "./host-store";
import { useUpdateStore } from "./update-store";

const invoke = vi.fn<Invoke>();
const listeners = new Map<string, (payload: unknown) => void>();
const get = useUpdateStore.getState;
const release: UpdateInfo = { version: "0.3.0", major: false, notes: null };
const major: UpdateInfo = { version: "1.0.0", major: true, notes: "Neue Hauptversion" };
const failure = { kind: "failed", message: "Suche fehlgeschlagen" };

beforeEach(() => {
  vi.useFakeTimers();
  useUpdateStore.setState(useUpdateStore.getInitialState(), true);
  useHostStore.setState(useHostStore.getInitialState(), true);
  useFriendStore.setState(useFriendStore.getInitialState(), true);
  listeners.clear();
  invoke.mockReset().mockResolvedValue(null);
  configureRequests({
    invoke,
    listen: async (event, handler) => {
      listeners.set(event, handler);
      return () => listeners.delete(event);
    },
  });
});

afterEach(() => {
  vi.clearAllTimers();
  vi.useRealTimers();
});

async function start(update: UpdateInfo) {
  invoke.mockResolvedValueOnce(true).mockResolvedValueOnce(update);
  expect(await get().start()).toBe(true);
  expect(get().available).toEqual(update);
}

describe("Updates suchen", () => {
  it("prüft nur bei aktiviertem Updater und startet keine Installation von selbst", async () => {
    invoke.mockResolvedValueOnce(false);
    await get().start();
    expect(await get().check()).toBe(false);
    expect(await get().install(release.version, vi.fn())).toBe(false);
    await vi.advanceTimersByTimeAsync(12 * 60 * 60 * 1000);
    expect(invoke).toHaveBeenCalledExactlyOnceWith("updates_enabled", undefined);
  });

  it("sucht einmal beim Start und alle sechs Stunden, auch nach Später", async () => {
    await start(release);
    await get().start();
    expect(invoke.mock.calls.map(([command]) => command)).toEqual(["updates_enabled", "check_update"]);
    get().postpone();
    expect(get().available).toBeNull();
    expect(await get().install(release.version, vi.fn())).toBe(false);
    invoke.mockResolvedValueOnce(release);
    await vi.advanceTimersByTimeAsync(6 * 60 * 60 * 1000 - 1);
    expect(invoke).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(1);
    expect(get().available).toEqual(release);
    expect(invoke).toHaveBeenCalledTimes(3);
  });

  it("zeigt Fehler nur nach manueller Suche und löscht sie bei Erfolg", async () => {
    invoke.mockResolvedValueOnce(true).mockRejectedValueOnce(failure).mockRejectedValueOnce(failure);
    await get().start();
    expect(get().error).toBeNull();
    expect(await get().check()).toBe(false);
    expect(get().error).toBe(failure.message);
    expect(await get().check()).toBe(true);
    expect(get()).toMatchObject({ phase: "current", available: null, error: null });
  });

  it("erlaubt die sofortige manuelle Suche nach Später und verhindert einen veralteten Klick", async () => {
    await start(release);
    get().postpone();
    invoke.mockResolvedValueOnce(major);
    expect(await get().check()).toBe(true);
    expect(get().available).toEqual(major);
    expect(await get().install(release.version, vi.fn())).toBe(false);
    expect(invoke).toHaveBeenCalledTimes(3);
  });
});

describe("Updates installieren", () => {
  it.each([
    { update: release, hosting: false, playing: false },
    { update: release, hosting: true, playing: false },
    { update: release, hosting: false, playing: true },
    { update: major, hosting: false, playing: false },
    { update: major, hosting: true, playing: true },
  ])(
    "übermittelt genau die bestätigten Folgen für $update.version, Hosten $hosting, Mitspielen $playing",
    async ({ update, hosting, playing }) => {
      await start(update);
      useHostStore.setState({
        status: {
          host_id: "id",
          name: "Alex",
          enabled: hosting,
          target_ip: null,
          target_ip_fixed: false,
          web_games: [],
          has_password: true,
          servers: [],
          friends: [],
        },
      });
      useFriendStore.setState({
        status: {
          name: "Alex",
          hosts: [
            {
              id: "host",
              name: "Max",
              path: null,
              loopback: "127.0.0.2",
              loopback_fallback: false,
              web_invites: [],
              state: { kind: playing ? "online" : "connecting" },
              servers: [],
            },
          ],
        },
      });
      const confirm = vi.fn(async () => true);
      expect(await get().install(update.version, confirm)).toBe(true);
      const connected = hosting || playing;
      if (update.major || connected) expect(confirm).toHaveBeenCalledExactlyOnceWith(update, connected);
      else expect(confirm).not.toHaveBeenCalled();
      expect(invoke).toHaveBeenLastCalledWith("install_update", {
        version: update.version,
        confirmMajor: update.major,
        confirmConnections: connected,
      });
      expect(get().phase).toBe("installed");
    },
  );

  it("zeigt eine gleichzeitig eintreffende Einladung erst nach der Rückfrage und installiert bei Abbruch nichts", async () => {
    await start(major);
    invoke.mockResolvedValueOnce({ start_error: null }).mockResolvedValueOnce([]).mockResolvedValueOnce(null);
    await useAppStore.getState().start();
    const question = { title: "Wechseln?", description: "Neue Hauptversion", confirmLabel: "Installieren" };
    const pending = get().install(major.version, () => useConfirmStore.getState().ask(question));
    expect(get().phase).toBe("confirming");
    expect(await get().check()).toBe(false);
    expect(await get().install(major.version, vi.fn())).toBe(false);
    invoke.mockResolvedValueOnce("friend-id");
    listeners.get("invite")?.(null);
    await vi.advanceTimersByTimeAsync(0);
    expect(useFriendStore.getState().addOpen).toBe(false);
    expect(useConfirmStore.getState().pending).toEqual(question);
    useConfirmStore.getState().answer(false);
    expect(await pending).toBe(false);
    expect(useFriendStore.getState()).toMatchObject({ addOpen: true, addDraft: "friend-id" });
    expect(get().phase).toBe("idle");
    expect(invoke.mock.calls.map(([command]) => command)).not.toContain("install_update");
  });

  it("meldet den Fortschritt und erlaubt nach einem Fehler einen neuen Versuch", async () => {
    await start(release);
    invoke.mockImplementationOnce(async () => {
      const notify = listeners.get("update-progress");
      notify?.(40);
      notify?.(5);
      expect(get().progress).toBe(40);
      notify?.(100);
      expect(get().progress).toBe(100);
      throw failure;
    });
    expect(await get().install(release.version, vi.fn())).toBe(false);
    expect(get()).toMatchObject({ phase: "idle", error: failure.message, progress: null, available: release });
    expect(listeners.has("update-progress")).toBe(false);
    expect(await get().install(release.version, vi.fn())).toBe(true);
    expect(get().error).toBeNull();
  });
});
