import { beforeEach, describe, expect, it, vi } from "vitest";

import type { FriendStatus, HostView } from "../requests/friend";
import * as friend from "../requests/friend";
import type { FriendView, HostStatus } from "../requests/host";
import * as host from "../requests/host";
import { contacts, isOnline } from "./contacts";
import { selectedHost, useFriendStore } from "./friend-store";
import { useHostStore } from "./host-store";

vi.mock("../requests/friend", () => ({ removeHost: vi.fn(async () => [null, null]) }));
vi.mock("../requests/host", () => ({ removeFriend: vi.fn(async () => [null, null]) }));

const guest = (id: string, online: boolean): FriendView => ({
  id,
  name: id,
  online,
  web_supported: true,
  path: null,
  app_version: null,
});
const seen = (id: string, state: HostView["state"]): HostView => ({
  id,
  name: id,
  state,
  loopback: "127.0.0.2",
  loopback_fallback: false,
  path: null,
  app_version: null,
  servers: [],
  web_invites: [],
});
const hosting = (friends: FriendView[]): HostStatus => ({
  host_id: "ich",
  enabled: false,
  name: "Ich",
  has_password: true,
  target_ip: "192.0.2.1",
  target_ip_fixed: false,
  servers: [],
  web_games: [],
  friends,
});
const joining = (hosts: HostView[]): FriendStatus => ({ name: "Ich", hosts });

describe("gemeinsame Freundesliste", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useHostStore.setState(useHostStore.getInitialState(), true);
    useFriendStore.setState(useFriendStore.getInitialState(), true);
  });

  it("zeigt nach einer angenommenen Einladung beiden Seiten den anderen", () => {
    expect(contacts(hosting([guest("max", true)]), joining([])).map((p) => p.id)).toEqual(["max"]);
    const other = contacts(hosting([]), joining([seen("alex", { kind: "present" })]));
    expect(other.map((p) => p.id)).toEqual(["alex"]);
    expect(isOnline(other[0]!)).toBe(true);
    expect(contacts(null, null)).toEqual([]);
  });

  it("führt eine Person mit beiden Rollen nur einmal und zeigt Anwesende zuerst", () => {
    const list = contacts(
      hosting([guest("anna", false), guest("max", false)]),
      joining([seen("max", { kind: "online" }), seen("zoe", { kind: "present" }), seen("ben", { kind: "connecting" })]),
    );
    expect(list.map((p) => p.id)).toEqual(["max", "zoe", "anna", "ben"]);
    expect(list[0]).toMatchObject({ guest: { id: "max" }, host: { id: "max" } });
  });

  it("wählt beim Mitspielen zuerst, wer hostet, dann wer online ist", () => {
    const away = seen("ben", { kind: "offline", reason: "" });
    const present = seen("zoe", { kind: "present" });
    const playing = seen("max", { kind: "online" });
    expect(selectedHost([away, present, playing], null)).toBe(playing);
    expect(selectedHost([away, present], null)).toBe(present);
    expect(selectedHost([away, present, playing], "ben")).toBe(away);
  });

  it("entfernt eine Person ganz und behält sie bei einem Fehler", async () => {
    useHostStore.setState({ status: hosting([guest("max", true)]), dialog: "friend", actionFriendId: "max" });
    useFriendStore.setState({ status: joining([seen("max", { kind: "online" })]) });
    vi.mocked(friend.removeHost).mockResolvedValueOnce([null, { kind: "failed", message: "Datei gesperrt" }]);
    expect(await useHostStore.getState().removeFriend("max")).toBe(false);
    expect(host.removeFriend).not.toHaveBeenCalled();
    expect(useFriendStore.getState().error).toBe("Datei gesperrt");
    expect(await useHostStore.getState().removeFriend("max")).toBe(true);
    expect(friend.removeHost).toHaveBeenLastCalledWith("max");
    expect(host.removeFriend).toHaveBeenCalledWith("max");
    expect(useHostStore.getState().dialog).toBeNull();
  });

  it("meldet sich bei reinen Gästen nicht vom fremden Host ab", async () => {
    useHostStore.setState({ status: hosting([guest("max", true)]) });
    expect(await useHostStore.getState().removeFriend("max")).toBe(true);
    expect(friend.removeHost).not.toHaveBeenCalled();
  });
});
