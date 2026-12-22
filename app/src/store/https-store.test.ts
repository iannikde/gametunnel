import { beforeEach, describe, expect, it, vi } from "vitest";

import type { HostView } from "../requests/friend";
import * as web from "../requests/web";
import { pendingInvites, useFriendStore } from "./friend-store";
import { useHostStore } from "./host-store";
import { useHttpsStore } from "./https-store";

vi.mock("../requests/web", () => ({
  httpsStatus: vi.fn(async () => ["missing", null]),
  installHttps: vi.fn(async () => [null, null]),
  removeHttps: vi.fn(async () => [null, null]),
  openWebGame: vi.fn(async () => [null, null]),
  openLocalWebGame: vi.fn(async () => [null, null]),
}));

const host: HostView = {
  id: "host",
  name: "Max",
  loopback: "127.0.0.2",
  loopback_fallback: false,
  state: { kind: "online" },
  servers: [],
  path: null,
  app_version: null,
  web_invites: [{ id: "spiel", name: "Himmelsinsel" }],
};
const status = { name: "Alex", hosts: [host] };
const invite = { hostId: host.id, inviteId: "spiel" };

describe("Browser-Spiele und lokales HTTPS", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useHttpsStore.setState(useHttpsStore.getInitialState(), true);
    useHostStore.setState(useHostStore.getInitialState(), true);
    useFriendStore.setState({ ...useFriendStore.getInitialState(), status, invitations: [invite] }, true);
  });

  it("meldet pro Host nur neue Einladungen und entfernt verfallene", () => {
    const other = { ...host, id: "zweiter-host" };
    const second = { ...invite, hostId: other.id };
    const both = { ...status, hosts: [host, other] };
    const offline = { ...status, hosts: [{ ...host, state: { kind: "connecting" as const } }] };
    expect(pendingInvites(both, null, [])).toEqual([invite, second]);
    expect(pendingInvites(both, both, [invite, second])).toEqual([invite, second]);
    expect(pendingInvites(status, both, [invite, second])).toEqual([invite]);
    expect(pendingInvites(offline, status, [invite])).toEqual([]);
    useFriendStore.getState().acknowledge(invite);
    const { invitations } = useFriendStore.getState();
    expect(pendingInvites(status, status, invitations)).toEqual([]);
    expect(pendingInvites(both, status, invitations)).toEqual([second]);
    expect(web.httpsStatus).not.toHaveBeenCalled();
    expect(web.openWebGame).not.toHaveBeenCalled();
  });

  it("öffnet das eigene Spiel ohne aktives Hosten, Freund oder Einladung", async () => {
    const target = { gameId: "lokal" };
    const { play } = useHttpsStore.getState();
    useHostStore.setState({
      status: {
        name: "Alex",
        host_id: "ich",
        enabled: false,
        has_password: false,
        target_ip: null,
        target_ip_fixed: false,
        friends: [],
        servers: [],
        web_games: [{ id: target.gameId, name: "Rennen", port: 5173 }],
      },
    });
    expect(await play(target, async () => false)).toBe(false);
    expect(web.openLocalWebGame).not.toHaveBeenCalled();
    expect(await play(target, async () => true)).toBe(true);
    expect(web.installHttps).toHaveBeenCalledOnce();
    expect(web.openLocalWebGame).toHaveBeenCalledExactlyOnceWith(target.gameId);
    expect(web.openWebGame).not.toHaveBeenCalled();
    expect(useFriendStore.getState()).toMatchObject({ hostId: null, invitations: [invite] });
    useHostStore.setState({ status: null });
    expect(await play(target, async () => true)).toBe(false);
    expect(web.openLocalWebGame).toHaveBeenCalledOnce();
  });

  it("installiert und öffnet ohne ausdrückliche Zustimmung nichts", async () => {
    const { play, configure } = useHttpsStore.getState();
    const decline = vi.fn(async () => false);
    expect(await play(invite, decline)).toBe(false);
    expect(await configure("install", decline)).toBe(false);
    useHttpsStore.setState({ status: "ready" });
    expect(await configure("remove", decline)).toBe(false);
    expect(decline).toHaveBeenCalledTimes(3);
    expect(web.installHttps).not.toHaveBeenCalled();
    expect(web.removeHttps).not.toHaveBeenCalled();
    expect(web.openWebGame).not.toHaveBeenCalled();
    expect(useFriendStore.getState().invitations).toEqual([invite]);
  });

  it("stoppt bei während der Zustimmung verfallener Einladung vor der Einrichtung", async () => {
    const { play } = useHttpsStore.getState();
    expect(
      await play(invite, async () => {
        useFriendStore.setState({ status: { ...status, hosts: [] } });
        return true;
      }),
    ).toBe(false);
    expect(web.installHttps).not.toHaveBeenCalled();
    expect(web.openWebGame).not.toHaveBeenCalled();
  });

  it("richtet HTTPS beim ersten Öffnen ein und überprüft das Vertrauen beim erneuten Öffnen", async () => {
    const consent = vi.fn(async () => true);
    const { play, configure } = useHttpsStore.getState();
    const opening = play(invite, consent);
    expect(await play(invite, consent)).toBe(false);
    expect(await opening).toBe(true);
    expect(web.installHttps).toHaveBeenCalledOnce();
    expect(web.openWebGame).toHaveBeenCalledExactlyOnceWith("host", "spiel");
    expect(useFriendStore.getState()).toMatchObject({ hostId: "host", invitations: [] });
    vi.mocked(web.httpsStatus).mockResolvedValueOnce(["ready", null]);
    expect(await play(invite, consent)).toBe(true);
    expect(consent).toHaveBeenCalledOnce();
    expect(web.installHttps).toHaveBeenCalledOnce();
    expect(web.openWebGame).toHaveBeenCalledTimes(2);
    expect(await configure("remove", consent)).toBe(true);
    expect(web.removeHttps).toHaveBeenCalledOnce();
    expect(useHttpsStore.getState().status).toBe("missing");
  });

  it("erneuert vor dem Öffnen nur nach eigener Zustimmung", async () => {
    const { play } = useHttpsStore.getState();
    vi.mocked(web.httpsStatus).mockResolvedValueOnce(["renew", null]).mockResolvedValueOnce(["renew", null]);
    const decline = vi.fn(async () => false);
    expect(await play(invite, decline)).toBe(false);
    expect(decline).toHaveBeenCalledExactlyOnceWith("renew");
    expect(web.installHttps).not.toHaveBeenCalled();
    expect(web.openWebGame).not.toHaveBeenCalled();
    const consent = vi.fn(async () => true);
    expect(await play(invite, consent)).toBe(true);
    expect(consent).toHaveBeenCalledExactlyOnceWith("renew");
    expect(web.installHttps).toHaveBeenCalledOnce();
    expect(web.openWebGame).toHaveBeenCalledExactlyOnceWith("host", "spiel");
    expect(useHttpsStore.getState().status).toBe("ready");
  });

  it.each(["renew", "remove"] as const)("lässt bei einem abgelaufenen Zertifikat die Wahl %s zu", async (action) => {
    const { refresh, configure } = useHttpsStore.getState();
    vi.mocked(web.httpsStatus).mockResolvedValueOnce(["renew", null]);
    expect(await refresh()).toBe(true);
    const consent = vi.fn(async () => true);
    expect(await configure("install", consent)).toBe(false);
    expect(await configure(action, consent)).toBe(true);
    expect(consent).toHaveBeenCalledExactlyOnceWith(action);
    expect(web.installHttps).toHaveBeenCalledTimes(action === "renew" ? 1 : 0);
    expect(web.removeHttps).toHaveBeenCalledTimes(action === "remove" ? 1 : 0);
    expect(useHttpsStore.getState().status).toBe(action === "remove" ? "missing" : "ready");
  });

  it("zeigt auf nicht unterstützten Systemen keine Rückfrage zum Zertifikat", async () => {
    const { play, configure } = useHttpsStore.getState();
    vi.mocked(web.httpsStatus).mockResolvedValueOnce(["unsupported", null]);
    const consent = vi.fn(async () => true);
    expect(await play(invite, consent)).toBe(false);
    expect(await configure("install", consent)).toBe(false);
    expect(await configure("renew", consent)).toBe(false);
    expect(await configure("remove", consent)).toBe(false);
    expect(useHttpsStore.getState().status).toBe("unsupported");
    expect(consent).not.toHaveBeenCalled();
    expect(web.installHttps).not.toHaveBeenCalled();
    expect(web.removeHttps).not.toHaveBeenCalled();
    expect(web.openWebGame).not.toHaveBeenCalled();
  });

  it("verzichtet bei Fehlern auf einen unsicheren Ausweichweg und lässt erneutes Öffnen zu", async () => {
    const { play } = useHttpsStore.getState();
    vi.mocked(web.installHttps).mockResolvedValueOnce([null, { kind: "failed", message: "Abgelehnt" }]);
    expect(await play(invite, async () => true)).toBe(false);
    expect(web.openWebGame).not.toHaveBeenCalled();
    expect(useHttpsStore.getState()).toMatchObject({ failed: invite, error: "Abgelehnt", busy: false });
    expect(await play(invite, async () => true)).toBe(true);
    expect(useHttpsStore.getState()).toMatchObject({ failed: null, error: null });
  });
});
