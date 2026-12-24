import { expect, it, vi } from "vitest";

import { configureRequests } from "../requests/client";
import type { SplitLayout } from "../requests/couch";
import type { HostStatus } from "../requests/host";
import { activeGame, useFriendStore } from "../store/friend-store";
import { useHostStore } from "../store/host-store";
import { useHttpsStore } from "../store/https-store";
import { useStreamStore } from "../store/stream-store";
import { fakePlatform } from "./fake-backend";

it("öffnet beim Hosten nur Browser-Spiele und Pong lokal und lässt minimierte Spiele in Ruhe", async () => {
  const { invoke } = fakePlatform();
  await expect(invoke("couch_preview", { windowId: "1" })).rejects.toMatchObject({ message: expect.stringMatching(/minimiert/) });
  await invoke("web_share", { name: "Sternenjagd", address: "5173" });
  await expect(invoke("web_open_local", { gameId: "5173" })).resolves.toBeNull();
  await invoke("set_pong_enabled", { enabled: true });
  await invoke("couch_start", { windowId: null, fps: "60" });
  const host = (await invoke("host_status")) as HostStatus;
  const pong = host.web_games.find((game) => game.couch === "pong")!;
  expect(pong.fps).toBe("60");
  await invoke("couch_quality", { gameId: pong.id, resolution: "p540", fps: "auto" });
  await expect(invoke("stream_settings")).resolves.toEqual({ resolution: "p1080", fps: "auto" });
  await invoke("couch_pause", { gameId: pong.id, paused: true });
  const paused = (await invoke("host_status")) as HostStatus;
  expect(paused.web_games.find((game) => game.id === pong.id)).toMatchObject({ fps: "auto", paused: true });
  await invoke("couch_pause", { gameId: pong.id, paused: false });
  await expect(invoke("web_open_local", { gameId: pong.id })).resolves.toBeNull();
  const friendId = await invoke("set_self_invite_enabled", { enabled: true });
  await expect(invoke("web_open_self", { gameId: pong.id, friendId })).resolves.toBeNull();
});

it("fordert nach dem Beenden für die nächste Runde eine neue Einladung und Annahme", async () => {
  const platform = fakePlatform();
  const requests = vi.spyOn(platform, "invoke");
  configureRequests(platform);
  const hosting = useHostStore.getState;
  const joining = useFriendStore.getState;
  const { play } = useHttpsStore.getState();
  await Promise.all([hosting().start(), joining().start()]);
  const guest = hosting().status!.friends.find((friend) => friend.online && friend.web_supported)!;
  const opens = () => requests.mock.calls.filter(([command]) => command === "web_open");
  const consent = vi.fn(async () => true);

  hosting().openDialog("add-server", "window");
  const first = (await hosting().startCouch("1"))!;
  expect(await play({ gameId: first }, consent)).toBe(false);
  expect(consent).not.toHaveBeenCalled();
  await expect(platform.invoke("web_open_local", { gameId: first })).rejects.toMatchObject({ kind: "invalid" });
  expect(joining().invitations).toEqual([]);
  hosting().openCouchInvite(first);
  expect(await hosting().inviteWeb(first, guest.id)).toBe(true);
  const invite = joining().invitations[0]!;
  expect(opens()).toHaveLength(0);
  expect(await play(invite, consent)).toBe(true);
  const firstGame = () => hosting().status?.web_games.find((game) => game.id === first);
  expect(firstGame()).toMatchObject({ resolution: "p1080", fps: "30" });
  const stream = useStreamStore.getState;
  expect(await stream().customize(first, { fps: "30" })).toBe(false);
  expect(await stream().customize(first, { fps: "60" })).toBe(true);
  expect(firstGame()).toMatchObject({ resolution: "p1080", fps: "60" });
  expect(await stream().choose(first, "balanced")).toBe(true);
  expect(firstGame()).toMatchObject({ resolution: "p720", fps: "60" });
  expect(await hosting().pauseStream(first, true)).toBe(true);
  expect(firstGame()?.paused).toBe(true);
  expect(activeGame(joining().status, invite)).toBeDefined();
  expect(await hosting().pauseStream(first, true)).toBe(false);
  expect(await hosting().pauseStream(first, false)).toBe(true);
  expect(firstGame()?.paused).toBe(false);
  expect(activeGame(joining().status, invite)).toBeDefined();
  expect(joining().invitations).toEqual([]);
  expect(opens()).toHaveLength(1);
  hosting().openCouchInvite(first);
  expect(await hosting().stopWeb(first)).toBe(true);
  expect(hosting().dialog).toBeNull();
  expect(activeGame(joining().status, invite)).toBeUndefined();

  hosting().openDialog("add-server", "window");
  const layout: SplitLayout = {
    width: 1280,
    height: 720,
    guests: [guest.id],
    regions: [[640, 0, 640, 720]],
  };
  await expect(
    platform.invoke("couch_split", { layout: { ...layout, regions: [[0, 0, 640, 720], ...layout.regions] } }),
  ).rejects.toMatchObject({ kind: "invalid" });
  expect(await hosting().startSplit("3", layout, false)).toBe(true);
  const second = hosting().status!.web_games.find((game) => game.couch === "split")!.id;
  expect(second).not.toBe(first);
  expect(await play({ gameId: second }, consent)).toBe(false);
  await expect(platform.invoke("web_open_local", { gameId: second })).rejects.toMatchObject({ kind: "invalid" });
  expect(await hosting().pauseStream(first, true)).toBe(false);
  expect(await hosting().pauseStream(second, true)).toBe(true);
  expect(await hosting().pauseStream(second, false)).toBe(true);
  expect(await stream().customize(first, { resolution: "p360" })).toBe(false);
  expect(await stream().customize(first, { fps: "60" })).toBe(false);
  expect(await stream().customize(second, { fps: "15" })).toBe(true);
  expect(await stream().customize(second, { resolution: "auto" })).toBe(true);
  expect(hosting().status!.web_games.find((game) => game.id === second)).toMatchObject({ resolution: "auto", fps: "15" });
  expect(joining().invitations).toEqual([]);
  expect(await play(invite, consent)).toBe(false);
  hosting().openCouchInvite(second);
  expect(await hosting().inviteWeb(second, guest.id)).toBe(true);
  const next = joining().invitations[0]!;
  expect(activeGame(joining().status, next)?.name).toBe("Split-Screen · Spieler 2");
  expect(opens()).toHaveLength(1);
  expect(await play(next, consent)).toBe(true);
  expect(opens()).toHaveLength(2);
  expect(await hosting().stopWeb(second)).toBe(true);
  expect(activeGame(joining().status, next)).toBeUndefined();
});
