import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import * as couch from "../requests/couch";
import * as host from "../requests/host";
import { useCouchStore } from "./couch-store";
import { useHostStore } from "./host-store";
import { useStreamStore } from "./stream-store";
import { usePongStore } from "./pong-store";
import { useUpdateStore } from "./update-store";

vi.mock("../requests/couch", () => ({
  couchOptions: vi.fn(),
  couchQuality: vi.fn(async () => [null, null]),
  installDriver: vi.fn(),
  couchStatus: vi.fn(),
  couchStart: vi.fn(async () => [null, null]),
  openDriverPage: vi.fn(async () => [null, null]),
}));
vi.mock("../requests/host", () => ({ getHostStatus: vi.fn() }));

const options: couch.CouchOptions = {
  supported: true,
  driver: true,
  restart_required: false,
  minimized: [],
  windows: [["123", "Mein Spiel"]],
};
const missing: couch.CouchOptions = { ...options, driver: false, windows: [] };
const ready: host.HostStatus = {
  host_id: "host",
  enabled: true,
  name: "Host",
  has_password: true,
  target_ip: "192.0.2.1",
  target_ip_fixed: false,
  servers: [],
  web_games: [],
  friends: [],
};
const pong = { id: "p", name: "Doppel-Pong", port: 0, couch: "pong" } as const;
const windowGame = { id: "w", name: "Spielfenster", port: 0, couch: "window" } as const;
const setup = useCouchStore.getState;
const hosting = useHostStore.getState;

describe("Couch-Koop", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useStreamStore.setState(useStreamStore.getInitialState(), true);
    usePongStore.setState(usePongStore.getInitialState(), true);
    setup().reset();
    useUpdateStore.setState(useUpdateStore.getInitialState(), true);
    useHostStore.setState({ ...useHostStore.getInitialState(), status: ready }, true);
    vi.mocked(couch.couchOptions).mockResolvedValue([options, null]);
    vi.mocked(host.getHostStatus).mockResolvedValue([{ ...ready, web_games: [windowGame] }, null]);
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("startet Pong ohne Fenstersuche und stellt die bestätigte Spiel-ID zum Öffnen bereit", async () => {
    vi.mocked(host.getHostStatus).mockResolvedValue([{ ...ready, web_games: [pong] }, null]);
    hosting().openDialog("add-server", "couch");
    expect(await hosting().startCouch(null)).toBeNull();
    expect(couch.couchStart).not.toHaveBeenCalled();
    usePongStore.setState({ enabled: true });
    expect(await hosting().startCouch(null)).toBe(pong.id);
    expect(couch.couchOptions).not.toHaveBeenCalled();
    expect(couch.couchStart).toHaveBeenCalledExactlyOnceWith(null, false, "p1080", "30");
    expect(hosting().dialog).toBeNull();
    hosting().openDialog("add-server", "couch");
    expect(await hosting().startCouch(null)).toBeNull();
    expect(couch.couchStart).toHaveBeenCalledOnce();
  });

  it("verwaltet nur die aktuelle Auswahl und verlangt eine ausdrückliche Bestätigung", async () => {
    hosting().openDialog("add-server", "window");
    await setup().refresh();
    const confirm = vi.fn(async () => true);
    expect(await setup().startWindow(confirm)).toBe(false);
    setup().choose("unbekannt");
    expect(await setup().startWindow(confirm)).toBe(false);
    expect(confirm).not.toHaveBeenCalled();
    setup().choose("123");
    expect(await setup().startWindow(async () => false)).toBe(false);
    expect(couch.couchStart).not.toHaveBeenCalled();
    expect(await setup().startWindow(confirm)).toBe(true);
    expect(confirm).toHaveBeenCalledExactlyOnceWith("Mein Spiel");
    expect(couch.couchStart).toHaveBeenCalledExactlyOnceWith("123", false, "p1080", "30");
    expect(hosting().dialog).toBeNull();
  });

  it("behält die gewählten Streamwerte für weitere Runden", async () => {
    hosting().openDialog("add-server", "window");
    await setup().refresh();
    expect(useStreamStore.getState().settings).toEqual({ resolution: "p1080", fps: "30" });
    setup().choose("123");
    await useStreamStore.getState().choose(null, "balanced");
    expect(await setup().startWindow(async () => true)).toBe(true);
    expect(couch.couchStart).toHaveBeenCalledExactlyOnceWith("123", false, "p720", "60");
    setup().reset();
    expect(useStreamStore.getState().settings).toEqual({ resolution: "p720", fps: "60" });
    expect(setup()).toMatchObject({ windowId: "", shareAudio: false });
  });

  it("verwirft eine Bestätigung, wenn sich die Bildrate in der Zwischenzeit geändert hat", async () => {
    hosting().openDialog("add-server", "window");
    await setup().refresh();
    setup().choose("123");
    const pending = setup().startWindow(async () => true);
    await useStreamStore.getState().customize(null, { fps: "15" });
    expect(await pending).toBe(false);
    expect(couch.couchStart).not.toHaveBeenCalled();
  });

  it("bindet die Tonfreigabe an die bestätigte Fensterauswahl", async () => {
    hosting().openDialog("add-server", "window");
    await setup().refresh();
    setup().choose("123");
    expect(setup().shareAudio).toBe(false);
    setup().setAudio(true);
    setup().choose("123");
    expect(setup().shareAudio).toBe(false);
    expect(
      await setup().startWindow(async () => {
        setup().setAudio(true);
        return true;
      }),
    ).toBe(false);
    expect(couch.couchStart).not.toHaveBeenCalled();
    expect(await setup().startWindow(async () => true)).toBe(true);
    expect(couch.couchStart).toHaveBeenCalledExactlyOnceWith("123", true, "p1080", "30");
    setup().reset();
    expect(setup().shareAudio).toBe(false);
  });

  it("vermeidet Verwechslungen bei zwei Fenstern mit gleichem Titel", async () => {
    hosting().openDialog("add-server", "window");
    vi.mocked(couch.couchOptions).mockResolvedValue([
      {
        ...options,
        windows: [
          ["1", "Mein Spiel"],
          ["2", " Mein Spiel "],
        ],
      },
      null,
    ]);
    await setup().refresh();
    setup().choose("2");
    expect(await setup().startWindow(async () => true)).toBe(false);
    expect(setup().error).toMatch(/Mehrere Fenster/);
    expect(setup().error).not.toMatch(/Minimier/);
    expect(couch.couchStart).not.toHaveBeenCalled();
  });

  it("nutzt bei minimierten Fenstern unverändert die gewählte Kennung und den echten Titel", async () => {
    hosting().openDialog("add-server", "window");
    vi.mocked(couch.couchOptions).mockResolvedValueOnce([{ ...options, minimized: ["123"] }, null]);
    await setup().refresh();
    setup().choose("123");
    const confirm = vi.fn(async () => true);
    expect(await setup().startWindow(confirm)).toBe(true);
    expect(confirm).toHaveBeenCalledExactlyOnceWith("Mein Spiel");
    expect(couch.couchStart).toHaveBeenCalledExactlyOnceWith("123", false, "p1080", "30");
  });

  it("startet nach Abbruch kein Fenster und verwirft veraltete Suchergebnisse", async () => {
    hosting().openDialog("add-server", "window");
    const loading = setup().refresh();
    setup().reset();
    expect(await loading).toBe(false);
    expect(setup().options).toBeNull();
    await setup().refresh();
    setup().choose("123");
    const pending = setup().startWindow(async () => true);
    setup().reset();
    expect(await pending).toBe(false);
    expect(couch.couchStart).not.toHaveBeenCalled();
  });

  it("öffnet die Treiberseite nur auf Anfrage und startet ohne Treiber keinen Controller", async () => {
    hosting().openDialog("add-server", "window");
    vi.mocked(couch.couchOptions).mockResolvedValueOnce([{ ...options, driver: false }, null]);
    await setup().refresh();
    expect(couch.openDriverPage).not.toHaveBeenCalled();
    await setup().openDriver();
    expect(couch.openDriverPage).toHaveBeenCalledOnce();
    setup().choose("123");
    expect(await setup().startWindow(async () => true)).toBe(false);
    expect(couch.couchStart).not.toHaveBeenCalled();
  });

  describe("Optionale Treiberinstallation", () => {
    beforeEach(async () => {
      hosting().openDialog("add-server", "window");
      vi.mocked(couch.couchOptions).mockResolvedValueOnce([missing, null]);
      await setup().refresh();
      vi.mocked(couch.installDriver).mockResolvedValue(["restart", null]);
    });

    it("installiert nur nach Bestätigung für die noch geöffnete Auswahl", async () => {
      expect(await setup().setupDriver(async () => false)).toBe(false);
      const request = setup().setupDriver(async () => true);
      hosting().closeDialog();
      expect(await request).toBe(false);
      hosting().openDialog("add-server", "window");
      const stale = setup().setupDriver(async () => true);
      setup().reset();
      expect(await stale).toBe(false);
      expect(couch.installDriver).not.toHaveBeenCalled();
    });

    it.each([options, { ...missing, supported: false }, { ...missing, restart_required: true }])(
      "bietet bei vorhandenem Treiber oder fehlender Unterstützung keine Installation an",
      async (result) => {
        vi.mocked(couch.couchOptions).mockResolvedValueOnce([result, null]);
        await setup().refresh();
        const confirm = vi.fn(async () => true);
        expect(await setup().setupDriver(confirm)).toBe(false);
        expect(confirm).not.toHaveBeenCalled();
        expect(couch.installDriver).not.toHaveBeenCalled();
      },
    );

    it.each(["confirming", "installing", "installed"] as const)("startet bei laufendem App-Update (%s) keinen Treiber", async (phase) => {
      const pending = setup().setupDriver(async () => true);
      useUpdateStore.setState({ phase });
      expect(await pending).toBe(false);
      expect(await setup().setupDriver(async () => true)).toBe(false);
      expect(setup().error).toContain("GameTunnel-Update");
      expect(couch.installDriver).not.toHaveBeenCalled();
    });

    it("vermeidet parallele Setups, auch beim Schließen und erneuten Öffnen", async () => {
      let finish!: () => void;
      vi.mocked(couch.installDriver).mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            finish = () => resolve(["restart", null]);
          }),
      );
      const confirm = vi.fn(async () => true);
      const first = setup().setupDriver(confirm);
      expect(await setup().setupDriver(confirm)).toBe(false);
      expect(setup().installingDriver).toBe(true);
      hosting().closeDialog();
      setup().reset();
      hosting().openDialog("add-server", "window");
      expect(await setup().refresh()).toBe(false);
      expect(await setup().setupDriver(confirm)).toBe(false);
      finish();
      expect(await first).toBe(true);
      expect(setup().installingDriver).toBe(false);
      expect(setup().options?.restart_required).toBe(true);
      expect(await setup().setupDriver(confirm)).toBe(false);
      expect(confirm).toHaveBeenCalledOnce();
      expect(couch.installDriver).toHaveBeenCalledOnce();
      expect(couch.couchStart).not.toHaveBeenCalled();
    });

    it("zeigt nach einem Fehler die Ursache und prüft bei Bereitschaft erneut die Fenster", async () => {
      vi.mocked(couch.installDriver).mockResolvedValueOnce([null, { kind: "failed", message: "Download abgebrochen" }]);
      expect(await setup().setupDriver(async () => true)).toBe(false);
      expect(setup().error).toBe("Download abgebrochen");
      expect(setup().installingDriver).toBe(false);
      vi.mocked(couch.installDriver).mockResolvedValueOnce(["ready", null]);
      expect(await setup().setupDriver(async () => true)).toBe(true);
      expect(setup().options).toEqual(options);
      expect(setup().error).toBeNull();
      expect(setup().windowId).toBe("");
      expect(couch.couchStart).not.toHaveBeenCalled();
    });
  });

  it("fragt nur den aktiven Controller ab und beendet die Abfrage beim Schließen", async () => {
    vi.useFakeTimers();
    vi.mocked(couch.couchStatus).mockResolvedValueOnce(["Veraltet", null]).mockResolvedValue(["Bereit", null]);
    const old = setup().watch("a");
    const stop = setup().watch("b");
    old();
    await vi.advanceTimersByTimeAsync(1_100);
    expect(setup().status).toBe("Bereit");
    expect(couch.couchStatus).toHaveBeenCalledTimes(3);
    stop();
    expect(setup().status).toBeNull();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(couch.couchStatus).toHaveBeenCalledTimes(3);
  });
});
