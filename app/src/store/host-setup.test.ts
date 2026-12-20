import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { onHostStatus } from "../requests/events";
import * as host from "../requests/host";
import { hostStep, useHostStore } from "./host-store";

vi.mock("../requests/events", () => ({ onHostStatus: vi.fn() }));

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
