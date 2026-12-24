import { beforeEach, describe, expect, it, vi } from "vitest";

import * as couch from "../requests/couch";
import type { HostStatus } from "../requests/host";
import { useCouchStore } from "./couch-store";
import { useHostStore } from "./host-store";
import { useStreamStore } from "./stream-store";
import { completeRegions, presetRegions, rectangle, regionProblem, type Region } from "./split-layout";
import { useSplitStore } from "./split-store";

vi.mock("../requests/couch", () => ({ couchPreview: vi.fn(), couchSplit: vi.fn(), couchQuality: vi.fn(async () => [null, null]) }));

const image = { width: 1281, height: 721, image: "data:image/jpeg;base64,abc" };
const online = { online: true, app_version: null, web_supported: true, path: null };
const host: HostStatus = {
  host_id: "host",
  name: "Host",
  servers: [],
  enabled: true,
  target_ip: "192.0.2.1",
  target_ip_fixed: false,
  has_password: true,
  web_games: [],
  friends: [
    { ...online, id: "a", name: "Max" },
    { ...online, id: "b", name: "Mia" },
    { ...online, id: "c", name: "Sam" },
    { ...online, id: "d", name: "Lena", online: false },
    { ...online, id: "e", name: "Kim", web_supported: false },
  ],
};
const setup = useSplitStore.getState;
const hosting = useHostStore.getState;
const windowId = "23";

describe("Geteiltes Spielbild", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useStreamStore.setState(useStreamStore.getInitialState(), true);
    vi.mocked(couch.couchPreview).mockResolvedValue([image, null]);
    vi.mocked(couch.couchSplit).mockResolvedValue([null, null]);
    useHostStore.setState({ ...useHostStore.getInitialState(), status: host }, true);
    hosting().openDialog("add-server", "window");
    useCouchStore.setState({
      shareAudio: false,
      windowId,
      options: { supported: true, driver: true, restart_required: false, minimized: [], windows: [[windowId, "Rennen"]] },
    });
    setup().begin();
  });

  it.each([2, 3, 4])("markiert bei %i Plätzen nur die Gastbereiche eines ungeraden Bildes", (count) => {
    const views = { guests: ["a", "b", "c"].slice(0, count - 1), fullGuests: [] };
    for (const preset of ["vertical", "horizontal", "grid"] as const) {
      const parts = presetRegions(image, views, preset);
      expect(parts).toHaveLength(count - 1);
      expect(completeRegions(image, views, parts)).toBe(true);
      const columns = preset === "vertical" ? count : preset === "grid" ? 2 : 1;
      const rows = Math.ceil(count / columns);
      const hostArea = Math.round(image.width / columns) * Math.round(image.height / rows);
      if (preset !== "grid" || count !== 3)
        expect(parts.reduce((sum, area) => sum + area![2] * area![3], 0) + hostArea).toEqual(image.width * image.height);
    }
  });

  it("erlaubt angrenzende Bereiche ab 32 Pixeln und verwirft ungültige Kanten", () => {
    const first: Region = [0, 0, 32, 32];
    expect(completeRegions(image, { guests: ["a", "b"], fullGuests: [] }, [first, [32, 0, 32, 32]])).toBe(true);
    const invalid: Region[] = [
      [31, 0, 32, 32],
      [32, 0, 31, 32],
      [32, 0, 32, 31],
      [-1, 0, 32, 32],
      [1, 1, 2000, 400],
      [32, 0.5, 50, 100],
    ];
    for (const region of invalid) expect(regionProblem(image, [first, null], 1, region)).toBeTruthy();
    expect(rectangle({ x: 120, y: 80 }, { x: 20, y: 10 })).toEqual([20, 10, 100, 70]);
  });

  it("nimmt nur bei bewusster Vorschau auf und bindet jeden verbundenen Gast an genau einen Platz", async () => {
    setup().changeSeats(4);
    for (const id of ["d", "e", "host", "unbekannt"]) setup().assign(0, id);
    expect(setup().guests).toEqual(["", "", ""]);
    setup().assign(0, "a");
    setup().assign(1, "a");
    expect(await setup().capture()).toBe(false);
    expect(couch.couchPreview).not.toHaveBeenCalled();
    setup().assign(1, "b");
    setup().assign(2, "c");
    useHostStore.setState({ status: { ...host, enabled: false } });
    expect(await setup().capture()).toBe(false);
    useHostStore.setState({ status: host });
    expect(await setup().capture()).toBe(true);
    expect(couch.couchPreview).toHaveBeenCalledExactlyOnceWith(windowId);
    expect(await setup().start(async () => false)).toBe(false);
    expect(couch.couchSplit).not.toHaveBeenCalled();
    expect(await setup().start(async () => true)).toBe(true);
    expect(couch.couchSplit).toHaveBeenCalledExactlyOnceWith(
      windowId,
      {
        width: image.width,
        height: image.height,
        guests: ["a", "b", "c"],
        regions: [
          [641, 0, 640, 361],
          [0, 361, 641, 360],
          [641, 361, 640, 360],
        ],
      },
      false,
      "p1080",
      "30",
    );
    expect(hosting().dialog).toBeNull();
    expect(setup().preview).toBeNull();
  });

  it("bindet das ganze Spielfenster an einzelne Gäste und überträgt die Freigabe nie auf einen neuen Platz", async () => {
    setup().changeSeats(3);
    setup().assign(0, "a");
    setup().assign(1, "b");
    setup().setFullGuests(["a", "c"], true);
    setup().setFullGuests([""], true);
    expect(setup().fullGuests).toEqual([]);
    setup().setFullGuests(["b", "a"], true);
    expect(setup().fullGuests).toEqual(["a", "b"]);
    setup().assign(0, "c");
    expect(setup().fullGuests).toEqual(["b"]);
    setup().changeSeats(2);
    setup().changeSeats(3);
    setup().assign(1, "b");
    expect(setup().fullGuests).toEqual([]);
    setup().setFullGuests(["b"], true);
    const loading = setup().capture();
    setup().setFullGuests(["c"], true);
    expect(await loading).toBe(true);
    setup().setFullGuests(["b"], false);
    const confirm = vi.fn(async () => true);
    expect(await setup().start(confirm)).toBe(true);
    expect(confirm).toHaveBeenCalledExactlyOnceWith("Rennen", ["c", "b"], ["b"]);
    expect(vi.mocked(couch.couchSplit).mock.calls[0]?.[1]).toMatchObject({
      guests: ["c", "b"],
      full_guests: ["b"],
      regions: [[641, 0, 640, 361], null],
    });
    expect(setup().fullGuests).toEqual([]);
  });

  it("sendet bei ganzem Bild für alle Gäste keine Rechtecke und öffnet keinen Editor", async () => {
    setup().changeSeats(4);
    setup().assign(0, "a");
    setup().assign(1, "b");
    setup().assign(2, "c");
    setup().setFullGuests(setup().guests, true);
    const narrow = { ...image, width: 48, height: 48 };
    vi.mocked(couch.couchPreview).mockResolvedValueOnce([narrow, null]);
    expect(await setup().capture()).toBe(true);
    expect(setup().active).toBe(-1);
    setup().choose(0);
    setup().mark([0, 0, 32, 32]);
    setup().editPixel(1, "8");
    setup().draw(1, { x: 2, y: 2 });
    expect(setup().regions).toEqual([null, null, null]);
    expect(completeRegions(narrow, setup(), setup().regions)).toBe(true);
    expect(await setup().start(async () => true)).toBe(true);
    expect(vi.mocked(couch.couchSplit).mock.calls[0]?.[1]).toEqual({
      width: 48,
      height: 48,
      guests: ["a", "b", "c"],
      full_guests: ["a", "b", "c"],
      regions: [null, null, null],
    });
  });

  it("überspringt unveränderte Vollbilder beim Zeichnen und erhält die ursprünglichen Plätze", async () => {
    setup().changeSeats(4);
    setup().assign(0, "a");
    setup().assign(1, "b");
    setup().assign(2, "c");
    setup().setFullGuests(["a"], true);
    await setup().capture();
    expect(setup().regions).toEqual([null, [0, 361, 641, 360], [641, 361, 640, 360]]);
    expect(setup().active).toBe(1);
    setup().choose(0);
    expect(setup().active).toBe(1);
    setup().preset(null);
    expect(setup().active).toBe(1);
    expect(await setup().start(async () => true)).toBe(false);
    setup().mark([0, 0, 300, 300]);
    expect(setup().active).toBe(2);
    setup().mark([300, 0, 500, 300]);
    expect(setup().regions).toEqual([null, [0, 0, 300, 300], [300, 0, 500, 300]]);
    setup().preset("horizontal");
    expect(setup().regions).toEqual([null, [0, 361, 1281, 180], [0, 541, 1281, 180]]);
    expect(await setup().start(async () => true)).toBe(true);
  });

  it("verwirft zusätzliche Gastgeberbereiche und widersprüchliche Freigaben", () => {
    const cropped = { guests: ["a"], fullGuests: [] };
    const whole = { guests: ["a"], fullGuests: ["a"] };
    const left: Region = [0, 0, 641, 721];
    const right: Region = [641, 0, 640, 721];
    expect(completeRegions(image, cropped, [left, right])).toBe(false);
    expect(completeRegions(image, cropped, [null])).toBe(false);
    expect(completeRegions(image, whole, [right])).toBe(false);
    expect(completeRegions(image, whole, [null])).toBe(true);
  });

  it("verwirft eine alte Bestätigung nach Änderung der Freigabe und lässt das optionale Feld nach Widerruf weg", async () => {
    setup().assign(0, "a");
    setup().setFullGuests(["a"], true);
    await setup().capture();
    const pending = setup().start(async () => true);
    setup().back();
    setup().setFullGuests(["a"], false);
    expect(await pending).toBe(false);
    expect(couch.couchSplit).not.toHaveBeenCalled();
    await setup().capture();
    expect(await setup().start(async () => true)).toBe(true);
    expect(vi.mocked(couch.couchSplit).mock.calls[0]?.[1]).not.toHaveProperty("full_guests");
  });

  it("markiert freie Rechtecke, bricht unvollständige Mausgesten ab und sperrt bei Überlappung", async () => {
    setup().changeSeats(3);
    setup().assign(0, "a");
    setup().assign(1, "b");
    await setup().capture();
    setup().preset(null);
    const confirm = vi.fn(async () => true);
    expect(await setup().start(confirm)).toBe(false);
    setup().draw(1, { x: 10, y: 15 });
    setup().move(1, { x: 500, y: 600 });
    setup().end(2, { x: 500, y: 600 });
    expect(setup().drag).toBeTruthy();
    setup().end(1);
    expect(setup().regions).toEqual([null, null]);
    setup().draw(2, { x: 500, y: 600 });
    setup().end(2, { x: 10, y: 15 });
    expect(setup().active).toBe(1);
    setup().mark([400, 10, 200, 600]);
    expect(setup().error).toMatch(/überschneidet sich mit Platz 2/);
    expect(await setup().start(confirm)).toBe(false);
    expect(confirm).not.toHaveBeenCalled();
    setup().mark([500, 10, 200, 600]);
    useCouchStore.getState().setAudio(true);
    await useStreamStore.getState().customize(null, { resolution: "auto", fps: "60" });
    expect(await setup().start(confirm)).toBe(true);
    expect(couch.couchSplit).toHaveBeenCalledExactlyOnceWith(
      windowId,
      {
        width: image.width,
        height: image.height,
        guests: ["a", "b"],
        regions: [
          [10, 15, 490, 585],
          [500, 10, 200, 600],
        ],
      },
      true,
      "auto",
      "60",
    );
  });

  it("verlangt nach geänderter Bildrate eine neue Bestätigung für den Split", async () => {
    setup().assign(0, "a");
    await setup().capture();
    const pending = setup().start(async () => true);
    await useStreamStore.getState().customize(null, { fps: "60" });
    expect(await pending).toBe(false);
    expect(couch.couchSplit).not.toHaveBeenCalled();
  });

  it("verwirft eine verspätete Vorschau sowie alte Freigaben nach einem Wechsel", async () => {
    setup().assign(0, "b");
    const pending = setup().capture();
    setup().reset();
    expect(await pending).toBe(false);
    expect(setup().preview).toBeNull();
    setup().begin();
    setup().assign(0, "b");
    await setup().capture();
    const confirming = setup().start(async () => true);
    setup().back();
    expect(await confirming).toBe(false);
    expect(setup().preview).toBeNull();
    expect(couch.couchSplit).not.toHaveBeenCalled();
  });

  it("sendet nur vollständig übernommene Pixelwerte", async () => {
    setup().assign(0, "a");
    await setup().capture();
    setup().editPixel(2, "550");
    expect(setup().pixelDraft).toEqual(["641", "0", "550", "721"]);
    const confirm = vi.fn(async () => true);
    expect(await setup().start(confirm)).toBe(false);
    expect(confirm).not.toHaveBeenCalled();
    setup().mark([0, 0, 550, 721]);
    expect(setup().pixelDraft).toBeNull();
    expect(await setup().start(confirm)).toBe(true);
    expect(vi.mocked(couch.couchSplit).mock.calls[0]?.[1].regions[0]).toEqual([0, 0, 550, 721]);
  });

  it("verhindert einen Start nach Trennung, Abbruch oder Fensterwechsel", async () => {
    setup().assign(0, "b");
    await setup().capture();
    const pending = setup().start(async () => true);
    useHostStore.setState({ status: { ...host, friends: [] } });
    expect(await pending).toBe(false);
    useHostStore.setState({ status: host });
    const old = setup().start(async () => true);
    useCouchStore.getState().choose("");
    expect(await old).toBe(false);
    useCouchStore.getState().choose(windowId);
    hosting().closeDialog();
    expect(await setup().start(async () => true)).toBe(false);
    expect(couch.couchSplit).not.toHaveBeenCalled();
  });

  it("zeigt Fehler der lokalen Vorschau und des Starts, ohne fremde Bilder anzuzeigen", async () => {
    setup().assign(0, "b");
    vi.mocked(couch.couchPreview).mockResolvedValueOnce([{ ...image, image: "https://example.invalid/" }, null]);
    expect(await setup().capture()).toBe(false);
    expect(setup().preview).toBeNull();
    vi.mocked(couch.couchPreview).mockResolvedValueOnce([null, { kind: "failed", message: "Fenster minimiert" }]);
    expect(await setup().capture()).toBe(false);
    expect(setup().error).toMatch(/minimiert/);
    await setup().capture();
    vi.mocked(couch.couchSplit).mockResolvedValueOnce([null, { kind: "invalid", message: "Neue Vorschau nötig" }]);
    expect(await setup().start(async () => true)).toBe(false);
    expect(hosting()).toMatchObject({ dialog: "add-server", formError: "Neue Vorschau nötig" });
  });
});
