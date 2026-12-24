import { beforeEach, describe, expect, it, vi } from "vitest";

import * as couch from "../requests/couch";
import { useStreamStore } from "./stream-store";

vi.mock("../requests/couch", () => ({
  streamSettings: vi.fn(),
  couchQuality: vi.fn(),
}));

const stream = useStreamStore.getState;
const game = { id: "runde", couch: "window", port: 0, name: "Spielfenster", resolution: "p1080", fps: "30" } as const;

describe("Streamqualität", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    useStreamStore.setState(useStreamStore.getInitialState(), true);
    vi.mocked(couch.couchQuality).mockResolvedValue([null, null]);
  });

  it.each([
    ["saver", "p540", "30"],
    ["balanced", "p720", "60"],
    ["quality", "p1080", "60"],
    ["auto", "auto", "auto"],
  ] as const)("speichert %s mit einem Aufruf und erkennt es nach dem Start", async (profile, resolution, fps) => {
    const settings = { resolution, fps };
    expect(await stream().choose(null, profile)).toBe(true);
    expect(couch.couchQuality).toHaveBeenCalledExactlyOnceWith(null, settings);
    useStreamStore.setState(useStreamStore.getInitialState(), true);
    vi.mocked(couch.streamSettings).mockResolvedValue([settings, null]);
    expect(await stream().load()).toBe(true);
    expect(stream()).toMatchObject({ settings, profile, gameId: null });
  });

  it("lässt beide manuellen Eingaben offen und übernimmt eine externe Empfehlung", async () => {
    stream().sync(game);
    await stream().choose(game.id, "balanced");
    await stream().choose(game.id, "custom");
    expect(couch.couchQuality).toHaveBeenCalledOnce();
    await stream().customize(game.id, { resolution: "p1080" });
    stream().sync({ ...game, fps: "60", paused: true });
    expect(stream().profile).toBe("custom");
    await stream().customize(game.id, { fps: "auto" });
    expect(stream().settings).toEqual({ resolution: "p1080", fps: "auto" });
    stream().sync({ ...game, resolution: "p540", fps: "30" });
    expect(stream().profile).toBe("saver");
    expect(couch.couchQuality).toHaveBeenCalledTimes(3);
  });

  it("verhindert gleichzeitige Änderungen und lässt die bestätigten Werte bei Fehlern stehen", async () => {
    stream().sync(game);
    vi.mocked(couch.couchQuality).mockResolvedValueOnce([null, { kind: "failed", message: "Speichern fehlgeschlagen" }]);
    const saving = stream().choose(game.id, "auto");
    expect(await stream().choose(game.id, "quality")).toBe(false);
    expect(await saving).toBe(false);
    expect(stream()).toMatchObject({ profile: "custom", busy: false, error: "Speichern fehlgeschlagen" });
    expect(couch.couchQuality).toHaveBeenCalledOnce();
  });

  it("überschreibt neuere Empfehlungen nicht mit einer verspäteten Antwort", async () => {
    stream().sync(game);
    const saving = stream().choose(game.id, "quality");
    stream().sync({ ...game, resolution: "p720", fps: "60" });
    expect(await saving).toBe(false);
    expect(stream().profile).toBe("balanced");
  });

  it("lädt nach Pong auch die im Relay-Test gespeicherte Auflösung", async () => {
    stream().sync({ id: "pong", couch: "pong", name: "Pong", port: 0, fps: "60" });
    vi.mocked(couch.streamSettings).mockResolvedValueOnce([{ resolution: "p720", fps: "60" }, null]);
    stream().sync();
    await Promise.resolve();
    expect(stream()).toMatchObject({ gameId: null, profile: "balanced" });
    expect(await stream().choose("pong", "auto")).toBe(false);
    expect(couch.couchQuality).not.toHaveBeenCalled();
  });
});
