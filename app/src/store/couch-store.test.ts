import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import * as couch from "../requests/couch";
import * as host from "../requests/host";
import { useCouchStore } from "./couch-store";
import { useHostStore } from "./host-store";

vi.mock("../requests/couch", () => ({
  couchOptions: vi.fn(),
  couchStatus: vi.fn(),
  couchStart: vi.fn(async () => [null, null]),
  openDriverPage: vi.fn(async () => [null, null]),
}));
vi.mock("../requests/host", () => ({ getHostStatus: vi.fn() }));

const options: couch.CouchOptions = { supported: true, driver: true, windows: [["123", "Mein Spiel"]] };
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
    setup().reset();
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
    expect(await hosting().startCouch(null)).toBe(pong.id);
    expect(couch.couchOptions).not.toHaveBeenCalled();
    expect(couch.couchStart).toHaveBeenCalledExactlyOnceWith(null);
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
    expect(couch.couchStart).toHaveBeenCalledExactlyOnceWith("123");
    expect(hosting().dialog).toBeNull();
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
    expect(couch.couchStart).not.toHaveBeenCalled();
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
