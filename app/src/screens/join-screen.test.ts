import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { onFriendStatus } from "../requests/events";
import * as friend from "../requests/friend";
import { useAppStore } from "../store/app-store";
import { matchesGame, selectedHost, selectedServer, useFriendStore } from "../store/friend-store";
import { HostCard } from "./host-card";

vi.mock("../requests/events", () => ({ onFriendStatus: vi.fn() }));
vi.mock("../requests/friend", () => ({
  getFriendStatus: vi.fn(),
  factorioAvailable: vi.fn(async () => [true, null]),
  startFactorio: vi.fn(async () => [null, { kind: "failed", message: "Spiel fehlt" }]),
}));

const game: friend.ServerView = {
  id: "s1",
  name: "Fabrik",
  profile_id: "satisfactory",
  hint: "Anweisung von 0.1",
  ports: [{ protocol: "udp", port: 7777 }],
  address: "127.0.0.2:7777",
  conflicts: [],
  status: "online",
};
const max: friend.HostView = {
  id: "max",
  name: "Max",
  app_version: null,
  state: { kind: "online" },
  servers: [game],
  loopback: "127.0.0.2",
  loopback_fallback: false,
  web_invites: [],
  path: null,
};
const second: friend.HostView = { ...max, id: "lena", name: "Lena", state: { kind: "needs_password", reason: "Passwort nötig" } };
const show = (host: friend.HostView) => renderToStaticMarkup(createElement(HostCard, { host, name: host.name }));

describe("Mitspielen", () => {
  it("zeigt die eigene Anleitung und verbirgt technische Werte unter den Details", () => {
    const html = show(max);
    const visible = html.split("<details")[0]!;
    expect(visible).toContain("Server-Manager");
    expect(visible).toContain("Port kopieren");
    expect(visible).not.toContain("127.0.0.2");
    expect(visible).not.toContain("7777");
    expect(visible).not.toContain("Anweisung von 0.1");
    expect(html).toContain("127.0.0.2");
    expect(html).not.toContain("Spiel wählen");
  });
  it("bietet für Minecraft nur die kombinierte Adresse an", () => {
    const html = show({ ...max, servers: [{ ...game, profile_id: "minecraft" }] });
    expect(html).toContain("Adresse kopieren");
    expect(html).not.toContain("Port kopieren");
    expect(html).toContain("Serveradresse");
  });
  it("merkt sich die Bestätigung nur für genau diese Verbindung und lässt sie zurücknehmen", () => {
    const store = useFriendStore.getState();
    expect(show(max)).toContain("Ja, merken");
    store.setSaved(max, game, true);
    const saved = useFriendStore.getState().savedGames[0]!;
    expect(matchesGame(saved, { ...max, name: "Neuer Name" }, game)).toBe(true);
    expect(matchesGame(saved, { ...max, id: "andere-id" }, game)).toBe(false);
    expect(matchesGame(saved, { ...max, loopback: "127.0.0.3" }, game)).toBe(false);
    expect(matchesGame(saved, max, { ...game, id: "s2" })).toBe(false);
    expect(matchesGame(saved, max, { ...game, profile_id: "minecraft" })).toBe(false);
    expect(matchesGame(saved, max, { ...game, ports: [{ protocol: "udp", port: 9000 }] })).toBe(false);
    store.setSaved(max, game, false);
    expect(useFriendStore.getState().savedGames).toEqual([]);
  });
  it("sperrt veraltete Verbindungsdaten und belegte Ports", () => {
    expect(show(second)).not.toContain("Adresse kopieren");
    expect(show({ ...max, state: { kind: "offline", reason: "Unterbrochen" } })).not.toContain("Adresse kopieren");
    expect(show({ ...max, servers: [{ ...game, conflicts: ["belegt"] }] })).not.toContain("Adresse kopieren");
    expect(show({ ...max, servers: [{ ...game, status: "offline" }] })).toContain("Adresse kopieren");
  });
  it("bevorzugt erreichbare Spiele, behält eine ausdrückliche Auswahl bei und wechselt bei Entfernung", () => {
    const offline = { ...game, id: "s2", status: "offline" as const };
    const unknown = { ...game, id: "s3", status: "unknown" as const };
    expect(selectedServer([offline, unknown, game])).toBe(game);
    expect(selectedServer([offline, unknown, { ...game, conflicts: ["belegt"] }])).toBe(unknown);
    expect(selectedServer([offline, game], "s2")).toBe(offline);
    expect(selectedServer([game], "s2")).toBe(game);
    expect(selectedHost([second, max], null)).toBe(max);
    expect(selectedHost([second, max], "lena")).toBe(second);
  });
  it("öffnet bekannte Einladungen auch beim Kaltstart ohne zweiten Dialog und startet nie selbst ein Spiel", async () => {
    const store = useFriendStore.getState();
    store.openAdd("lena");
    vi.mocked(friend.getFriendStatus).mockResolvedValue([{ name: "Alex", hosts: [max, second] }, null]);
    await store.start();
    expect(useFriendStore.getState()).toMatchObject({ addOpen: false, hostId: "lena" });
    const app = useAppStore.getState();
    app.preferJoining();
    expect(useAppStore.getState().tab).toBe("join");
    app.setTab("host");
    app.preferJoining();
    expect(useAppStore.getState().tab).toBe("host");
    store.openAdd("max");
    expect(useFriendStore.getState()).toMatchObject({ addOpen: false, hostId: "max" });
    store.selectServer("max", "s1");
    vi.mocked(onFriendStatus).mock.calls[0]![0]({ name: "Alex", hosts: [second] });
    expect(useFriendStore.getState().serverIds.max).toBeUndefined();
    expect(friend.startFactorio).not.toHaveBeenCalled();
    expect(await store.launchFactorio("max", "s1")).toBe(false);
    expect(friend.startFactorio).toHaveBeenCalledWith("max", "s1");
    expect(useFriendStore.getState()).toMatchObject({ launching: false, error: "Spiel fehlt" });
  });
});
