import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { onHostStatus } from "../requests/events";
import * as host from "../requests/host";
import * as web from "../requests/web";
import { couchGuests, hostStep, useHostStore } from "./host-store";

vi.mock("../requests/events", () => ({ onHostStatus: vi.fn() }));
vi.mock("../requests/web", () => ({
  detectWebGames: vi.fn(async () => [[5173], null]),
  shareWebGame: vi.fn(async () => [null, null]),
  inviteToWebGame: vi.fn(async () => [null, null]),
}));

vi.mock("../requests/host", () => ({
  addServer: vi.fn(async () => [null, null]),
  copyInvite: vi.fn(async () => [null, null]),
  detectServers: vi.fn(async () => [[], null]),
  getHostStatus: vi.fn(),
  setHostingEnabled: vi.fn(async () => [null, null]),
}));

const ready: host.HostStatus = {
  host_id: "host",
  name: "Gastgeber",
  target_ip: "192.0.2.1",
  target_ip_fixed: false,
  enabled: false,
  has_password: true,
  servers: [
    { id: "s1", profile_id: "minecraft", name: "Minecraft Java", hint: "", ports: [{ protocol: "tcp", port: 25565 }], status: "offline" },
  ],
  friends: [],
  web_games: [],
};

describe("Einrichtung zum Hosten", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useHostStore.setState(useHostStore.getInitialState(), true);
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("führt vom Spiel über das Passwort zum Start und wartet auf die Bestätigung des Dienstes", async () => {
    expect(hostStep({ ...ready, servers: [], has_password: false })).toBe("game");
    expect(hostStep({ ...ready, has_password: false })).toBe("password");
    expect(hostStep(ready)).toBe("start");
    useHostStore.setState({ status: ready });
    const { setEnabled, copyInvite } = useHostStore.getState();
    expect(await setEnabled(true)).toBe(true);
    expect(host.setHostingEnabled).toHaveBeenCalledWith(true);
    expect(await copyInvite()).toBe(false);
    expect(host.copyInvite).not.toHaveBeenCalled();
  });

  it.each([{ servers: [] }, { has_password: false }, { target_ip: null }])(
    "startet und kopiert bei unvollständiger Einrichtung nicht (%j)",
    async (missing) => {
      const { setEnabled, copyInvite } = useHostStore.getState();
      useHostStore.setState({ status: { ...ready, ...missing } });
      expect(await setEnabled(true)).toBe(false);
      useHostStore.setState({ status: { ...ready, ...missing, enabled: true } });
      expect(await copyInvite()).toBe(false);
      expect(host.copyInvite).not.toHaveBeenCalled();
      expect(host.setHostingEnabled).not.toHaveBeenCalled();
      expect(await setEnabled(false)).toBe(true);
      expect(host.setHostingEnabled).toHaveBeenCalledWith(false);
    },
  );

  it("führt bei einer gesperrten alten Serveradresse direkt zu den Einstellungen", () => {
    expect(hostStep({ ...ready, servers: [], target_ip_fixed: true, target_ip: null })).toBe("network");
  });

  it("verbindet für Couch-Koop ohne Spiel erst nach Passwort und bewusstem Start", async () => {
    vi.useFakeTimers();
    const empty = { ...ready, servers: [] };
    useHostStore.setState({ status: { ...empty, has_password: false } });
    const store = useHostStore.getState();
    store.openDialog("add-server", "couch");
    store.prepareCouch();
    expect(useHostStore.getState()).toMatchObject({ dialog: "password", couchLobby: true });
    expect(await store.setEnabled(true)).toBe(false);
    expect(await store.copyInvite()).toBe(false);
    useHostStore.setState({ status: empty, dialog: null });
    expect(host.setHostingEnabled).not.toHaveBeenCalled();
    expect(await store.setEnabled(true)).toBe(true);
    useHostStore.setState({ status: { ...empty, enabled: true } });
    expect(await store.copyInvite()).toBe(true);
    expect(await store.setEnabled(false)).toBe(true);
    expect(useHostStore.getState().couchLobby).toBe(false);
    vi.runAllTimers();
  });

  it("lässt im Splitscreen nur bereits zugewiesene Gäste einladen", async () => {
    vi.useFakeTimers();
    const game = { id: "split", name: "Rennen", couch: "split" as const, split_guests: ["a"], port: 0 };
    const friend = { id: "a", name: "Max", path: null, app_version: null, online: true, web_supported: true };
    const status = { ...ready, enabled: true, friends: [friend, { ...friend, id: "b" }], web_games: [game] };
    expect(couchGuests(status, game)).toEqual([friend]);
    useHostStore.setState({ status });
    const store = useHostStore.getState();
    store.openCouchInvite(game.id);
    expect(await store.inviteWeb(game.id, "b")).toBe(false);
    store.openFriend("b");
    expect(await store.inviteWeb(game.id)).toBe(false);
    store.openFriend("a");
    expect(await store.inviteWeb("alt")).toBe(false);
    expect(await store.inviteWeb(game.id)).toBe(true);
    expect(web.inviteToWebGame).toHaveBeenCalledExactlyOnceWith("a", game.id);
    vi.runAllTimers();
  });

  it("prüft die gewählte Runde und den Online-Status direkt vor dem Einladen neu", async () => {
    vi.useFakeTimers();
    const game = { id: "fenster", name: "Fenster", couch: "window" as const, port: 0 };
    const other = { id: "browser", name: "Browser", port: 5173 };
    const friend = { id: "a", name: "Max", path: null, app_version: null, online: true, web_supported: true };
    const friends = [
      friend,
      { ...friend, id: "b", online: false },
      { ...friend, id: "c", web_supported: false },
      { ...friend, id: ready.host_id },
    ];
    const status = { ...ready, enabled: true, friends, web_games: [game, other] };
    expect(couchGuests(status, game)).toEqual([friend]);
    useHostStore.setState({ status });
    const store = useHostStore.getState();
    store.openCouchInvite(game.id);
    expect(await store.inviteWeb(other.id, friend.id)).toBe(false);
    for (const id of ["b", "c", ready.host_id]) expect(await store.inviteWeb(game.id, id)).toBe(false);
    useHostStore.setState({ status: { ...status, friends: [{ ...friend, online: false }] } });
    expect(await store.inviteWeb(game.id, friend.id)).toBe(false);
    expect(web.inviteToWebGame).not.toHaveBeenCalled();
    useHostStore.setState({ status });
    expect(await store.inviteWeb(game.id, friend.id)).toBe(true);
    expect(await store.inviteWeb(game.id, friend.id)).toBe(false);
    expect(web.inviteToWebGame).toHaveBeenCalledExactlyOnceWith(friend.id, game.id);
    vi.runAllTimers();
  });

  it("findet lokale Spiele nur auf Wunsch und verwirft verspätete Ergebnisse", async () => {
    const store = useHostStore.getState();
    store.openDialog("add-server", "web");
    expect(web.detectWebGames).not.toHaveBeenCalled();
    const pending = store.detectWeb();
    store.closeDialog();
    expect(await pending).toBe(false);
    expect(useHostStore.getState().webPorts).toBeNull();
    store.openDialog("add-server", "web");
    expect(await store.detectWeb()).toBe(true);
    expect(useHostStore.getState().webPorts).toEqual([5173]);
    expect(web.shareWebGame).not.toHaveBeenCalled();
    store.setWebAddress(" http://localhost:5173/ ");
    expect(await store.shareWeb(" ")).toBe(true);
    expect(web.shareWebGame).toHaveBeenCalledExactlyOnceWith("Browser-Spiel", "http://localhost:5173/");
    expect(web.inviteToWebGame).not.toHaveBeenCalled();
  });

  it.each(["localhost:5173", "5173"])("übergibt auch %s ohne http-Präfix an die lokale Prüfung", async (address) => {
    const store = useHostStore.getState();
    store.openDialog("add-server", "web");
    store.setWebAddress(address);
    expect(await store.shareWeb("Sternenjagd")).toBe(true);
    expect(web.shareWebGame).toHaveBeenCalledExactlyOnceWith("Sternenjagd", address);
  });

  it("hostet auch nur ein Browser-Spiel und lädt ausschließlich den ausgewählten, kompatiblen Freund ein", async () => {
    vi.useFakeTimers();
    const game = { id: "spiel", name: "Rennen", port: 5173 };
    const friend = { id: "a", name: "Max", path: null, app_version: null, online: true, web_supported: true };
    const friends = [friend, { ...friend, id: "b", online: false }, { ...friend, id: "c", web_supported: false }];
    const status = { ...ready, servers: [], web_games: [game], friends };
    expect(hostStep({ ...status, has_password: false })).toBe("password");
    useHostStore.setState({ status });
    const store = useHostStore.getState();
    expect(await store.setEnabled(true)).toBe(true);
    store.openFriend("a");
    expect(await store.inviteWeb(game.id)).toBe(false);
    useHostStore.setState({ status: { ...status, enabled: true } });
    for (const id of ["b", "c"]) {
      store.openFriend(id);
      expect(await store.inviteWeb(game.id)).toBe(false);
    }
    store.openFriend("a");
    expect(await store.inviteWeb(game.id)).toBe(true);
    expect(web.inviteToWebGame).toHaveBeenCalledExactlyOnceWith("a", "spiel");
    expect(useHostStore.getState()).toMatchObject({ dialog: null, sentInvitation: { friendId: "a", gameId: game.id } });
    vi.runAllTimers();
    expect(useHostStore.getState().sentInvitation).toBeNull();
  });

  it("erlaubt die Einladung schon vor dem Start des Spielservers", async () => {
    vi.useFakeTimers();
    const status = { ...ready, enabled: true };
    expect(hostStep(status)).toBe("invite");
    useHostStore.setState({ status });
    expect(await useHostStore.getState().copyInvite()).toBe(true);
    expect(host.copyInvite).toHaveBeenCalledOnce();
    expect(useHostStore.getState().inviteCopied).toBe(true);
    vi.runAllTimers();
    expect(useHostStore.getState().inviteCopied).toBe(false);
  });

  it("gibt erkannte Server bei laufendem Hosten nur nach ausdrücklicher Bestätigung frei", async () => {
    const { addServer, detect } = useHostStore.getState();
    const proposal = { profileId: "satisfactory" };
    useHostStore.setState({ status: { ...ready, enabled: true } });
    vi.mocked(host.detectServers).mockResolvedValueOnce([[proposal.profileId], null]);
    await detect();
    expect(await addServer(proposal)).toBe(false);
    expect(await addServer(proposal, async () => false)).toBe(false);
    expect(host.addServer).not.toHaveBeenCalled();
    expect(await addServer(proposal, async () => true)).toBe(true);
    expect(host.addServer).toHaveBeenCalledExactlyOnceWith(proposal);
  });

  it("verwirft beim Wechsel des Server-PCs auch spät eintreffende Vorschläge", async () => {
    vi.mocked(host.getHostStatus).mockResolvedValueOnce([ready, null]);
    vi.mocked(host.detectServers).mockResolvedValueOnce([["satisfactory"], null]);
    await useHostStore.getState().start();
    expect(useHostStore.getState().detected).toEqual(["satisfactory"]);
    const update = vi.mocked(onHostStatus).mock.calls[0]![0];

    vi.mocked(host.detectServers)
      .mockResolvedValueOnce([["valheim"], null])
      .mockResolvedValueOnce([["factorio"], null]);
    const old = useHostStore.getState().detect();
    update({ ...ready, target_ip: "192.0.2.2" });
    expect(useHostStore.getState().detected).toEqual([]);
    expect(await old).toBe(false);
    expect(useHostStore.getState().detected).toEqual(["factorio"]);
  });

  it("meldet Fehler beim direkten Übernehmen im Reiter", async () => {
    useHostStore.setState({ status: { ...ready, servers: [] } });
    vi.mocked(host.addServer).mockResolvedValueOnce([null, { kind: "invalid", message: "Spiel unbekannt" }]);
    expect(await useHostStore.getState().addServer({ profileId: "unbekannt" })).toBe(false);
    expect(useHostStore.getState()).toMatchObject({ error: "Spiel unbekannt", formError: null, busy: false });
    expect(host.setHostingEnabled).not.toHaveBeenCalled();
  });
});
