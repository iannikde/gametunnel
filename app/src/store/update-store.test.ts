import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { configureRequests, type Invoke } from "../requests/client";
import type { UpdateCheck, UpdateInfo } from "../requests/update";
import { useAppStore } from "./app-store";
import { useConfirmStore } from "./confirm-store";
import { useFriendStore } from "./friend-store";
import { useHostStore } from "./host-store";
import { useUpdateStore } from "./update-store";

const invoke = vi.fn<Invoke>();
const listeners = new Map<string, (payload: unknown) => void>();
const get = useUpdateStore.getState;
const release: UpdateInfo = { version: "0.3.0", major: false, notes: null, experimental: false };
const major: UpdateInfo = { version: "1.0.0", major: true, notes: "Neue Hauptversion", experimental: false };
const preview: UpdateInfo = { version: "0.3.1-experimental.1", major: false, notes: null, experimental: true };
const failure = { kind: "failed", message: "Suche fehlgeschlagen" };

function result(available: UpdateInfo | null, partial = false): UpdateCheck {
  return {
    stable: available && !available.experimental ? available.version : release.version,
    available,
    experimental_unavailable: partial,
  };
}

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

async function start(update: UpdateInfo | null) {
  invoke
    .mockResolvedValueOnce(true)
    .mockResolvedValueOnce(update?.experimental ?? false)
    .mockResolvedValueOnce(result(update));
  expect(await get().start()).toBe(true);
  expect(get().available).toEqual(update);
}

describe("Updates suchen", () => {
  it("prüft nur bei aktiviertem Updater und startet keine Installation von selbst", async () => {
    invoke.mockResolvedValueOnce(false);
    await get().start();
    expect(await get().check()).toBe(false);
    expect(await get().setExperimental(true)).toBe(false);
    expect(await get().install(release.version, vi.fn())).toBe(false);
    await vi.advanceTimersByTimeAsync(12 * 60 * 60 * 1000);
    expect(invoke).toHaveBeenCalledExactlyOnceWith("updates_enabled", undefined);
  });

  it("sucht einmal beim Start und alle sechs Stunden, auch nach Später", async () => {
    await start(release);
    await get().start();
    expect(invoke.mock.calls.map(([command]) => command)).toEqual(["updates_enabled", "experimental_updates", "check_update"]);
    get().postpone();
    expect(get().available).toBeNull();
    expect(await get().install(release.version, vi.fn())).toBe(false);
    invoke.mockResolvedValueOnce(result(release));
    await vi.advanceTimersByTimeAsync(6 * 60 * 60 * 1000 - 1);
    expect(invoke).toHaveBeenCalledTimes(3);
    await vi.advanceTimersByTimeAsync(1);
    expect(get().available).toEqual(release);
    expect(invoke).toHaveBeenCalledTimes(4);
  });

  it("zeigt Fehler nur nach manueller Suche und löscht sie bei Erfolg", async () => {
    invoke.mockResolvedValueOnce(true).mockResolvedValueOnce(false).mockRejectedValueOnce(failure).mockRejectedValueOnce(failure);
    await get().start();
    expect(get().error).toBeNull();
    expect(await get().check()).toBe(false);
    expect(get().error).toBe(failure.message);
    invoke.mockResolvedValueOnce(result(null));
    expect(await get().check()).toBe(true);
    expect(get()).toMatchObject({ phase: "current", available: null, error: null });
  });

  it("erlaubt die sofortige manuelle Suche nach Später und verhindert einen veralteten Klick", async () => {
    await start(release);
    get().postpone();
    invoke.mockResolvedValueOnce(result(major));
    expect(await get().check()).toBe(true);
    expect(get().available).toEqual(major);
    expect(await get().install(release.version, vi.fn())).toBe(false);
    expect(invoke).toHaveBeenCalledTimes(4);
  });

  it("verwirft ein Angebot auch nach einer fehlgeschlagenen Hintergrundsuche", async () => {
    await start(release);
    invoke.mockRejectedValueOnce(failure);
    await vi.advanceTimersByTimeAsync(6 * 60 * 60 * 1000);
    expect(get()).toMatchObject({ phase: "idle", available: null, stable: null, error: null });
  });
});

describe("Experimentelle Updates", () => {
  it("wechselt erst nach dem Speichern, sucht erneut und lädt nichts herunter", async () => {
    await start(null);
    expect(get()).toMatchObject({ experimental: false, stable: "0.3.0", phase: "current" });
    invoke.mockClear().mockResolvedValueOnce(null).mockResolvedValueOnce(result(preview));
    const change = get().setExperimental(true);
    expect(get()).toMatchObject({ phase: "checking", experimental: false, stable: null });
    expect(await get().check()).toBe(false);
    expect(await get().setExperimental(true)).toBe(false);
    expect(await change).toBe(true);
    expect(get()).toMatchObject({ available: preview, experimental: true, stable: "0.3.0" });
    expect(invoke.mock.calls).toEqual([
      ["set_experimental_updates", { enabled: true }],
      ["check_update", undefined],
    ]);

    invoke.mockClear().mockResolvedValueOnce(null).mockResolvedValueOnce(result(null));
    const back = get().setExperimental(false);
    expect(get().available).toBeNull();
    expect(await get().install(preview.version, vi.fn())).toBe(false);
    expect(await back).toBe(true);
    expect(get()).toMatchObject({ phase: "current", available: null, experimental: false });
    expect(invoke.mock.calls).toEqual([
      ["set_experimental_updates", { enabled: false }],
      ["check_update", undefined],
    ]);
  });

  it("zeigt bei unbekannter Einstellung keinen Erfolg und lädt die Einstellung beim erneuten Suchen", async () => {
    invoke.mockResolvedValueOnce(true).mockRejectedValueOnce(failure);
    expect(await get().start()).toBe(false);
    expect(get()).toMatchObject({ phase: "idle", experimental: null, error: failure.message });
    expect(await get().setExperimental(true)).toBe(false);
    expect(invoke).toHaveBeenCalledTimes(2);
    invoke.mockResolvedValueOnce(true).mockResolvedValueOnce(result(preview));
    expect(await get().check()).toBe(true);
    expect(get()).toMatchObject({ experimental: true, available: preview, error: null });
  });

  it("behält die Einstellung bei einem Speicherfehler, verwirft aber das Angebot", async () => {
    await start(preview);
    invoke.mockRejectedValueOnce(failure);
    expect(await get().setExperimental(false)).toBe(false);
    expect(get()).toMatchObject({ experimental: true, available: null, error: failure.message, phase: "idle" });
    expect(invoke).toHaveBeenLastCalledWith("set_experimental_updates", { enabled: false });
  });

  it("behält nach erfolgtem Wechsel bei Suchfehlern nur die neue Einstellung", async () => {
    await start(preview);
    invoke.mockResolvedValueOnce(null).mockRejectedValueOnce(failure);
    expect(await get().setExperimental(false)).toBe(false);
    expect(get()).toMatchObject({ experimental: false, available: null, stable: null, error: failure.message, phase: "idle" });
    expect(await get().install(preview.version, vi.fn())).toBe(false);
  });

  it("weist ein experimentelles Angebot ohne Zustimmung zurück", async () => {
    await start(null);
    invoke.mockResolvedValueOnce(result(preview));
    expect(await get().check()).toBe(false);
    expect(get().available).toBeNull();
    expect(await get().install(preview.version, vi.fn())).toBe(false);
  });

  it("meldet bei fehlendem Suchstatus keine Aktualität", async () => {
    await start(preview);
    invoke.mockResolvedValueOnce({ stable: "0.3.0", available: null });
    expect(await get().check()).toBe(false);
    expect(get()).toMatchObject({ phase: "idle", available: null, stable: null });
    expect(get().error).toBeTruthy();
  });

  it.each([null, release])("zeigt eine unvollständige Suche mit stabilem Ergebnis %j", async (available) => {
    await start(preview);
    invoke.mockResolvedValueOnce(result(available, true));
    await get().check();
    expect(get()).toMatchObject({ experimentalUnavailable: true, stable: "0.3.0", phase: "idle", available });
    invoke.mockResolvedValueOnce(result(null));
    await get().check();
    expect(get()).toMatchObject({ experimentalUnavailable: false, phase: "current" });
  });

  it("fragt auch ohne laufende Verbindung nach und installiert bei Abbruch nichts", async () => {
    await start(preview);
    const confirm = vi.fn(async () => false);
    const pending = get().install(preview.version, confirm);
    expect(get().phase).toBe("confirming");
    expect(await get().setExperimental(false)).toBe(false);
    expect(await pending).toBe(false);
    expect(confirm).toHaveBeenCalledExactlyOnceWith(preview, false);
    expect(invoke).toHaveBeenLastCalledWith("check_update", undefined);
  });
});

describe("Updates installieren", () => {
  it.each([
    { update: release, hosting: false, playing: false },
    { update: release, hosting: true, playing: false },
    { update: release, hosting: false, playing: true },
    { update: major, hosting: false, playing: false },
    { update: major, hosting: true, playing: true },
    { update: preview, hosting: false, playing: false },
    { update: preview, hosting: true, playing: true },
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
              app_version: null,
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
      if (update.major || update.experimental || connected) expect(confirm).toHaveBeenCalledExactlyOnceWith(update, connected);
      else expect(confirm).not.toHaveBeenCalled();
      expect(invoke).toHaveBeenLastCalledWith("install_update", {
        version: update.version,
        confirmMajor: update.major,
        confirmExperimental: update.experimental,
        confirmConnections: connected,
      });
      expect(get().phase).toBe("installed");
    },
  );

  it("zeigt eine gleichzeitig eintreffende Einladung erst nach der Rückfrage und installiert bei Abbruch nichts", async () => {
    await start(major);
    invoke.mockImplementation(async (command) => {
      if (command === "app_info") return { start_error: null };
      if (command === "profiles") return [];
      if (command === "stream_settings") return { resolution: "p1080", fps: "30" };
      return null;
    });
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
      expect(await get().setExperimental(true)).toBe(false);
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
