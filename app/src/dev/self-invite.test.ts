import { expect, it, vi } from "vitest";

import { configureRequests } from "../requests/client";
import type { HostStatus } from "../requests/host";
import { useCouchStore } from "../store/couch-store";
import { useHostStore } from "../store/host-store";
import { sameTarget, useHttpsStore } from "../store/https-store";
import { useSelfInviteStore } from "../store/self-invite-store";
import { useSplitStore } from "../store/split-store";
import { useStreamStore } from "../store/stream-store";
import { fakePlatform } from "./fake-backend";

vi.mock("./split-preview", () => ({
  splitPreview: async () => ({ width: 1280, height: 720, image: "data:image/jpeg;base64,abc" }),
}));

it("testet ohne Hosten und ohne echten Gast nur den bestätigten eigenen Platz der aktiven Runde", async () => {
  const platform = fakePlatform();
  const calls = vi.spyOn(platform, "invoke");
  configureRequests(platform);
  const host = useHostStore.getState;
  const self = useSelfInviteStore.getState;
  const split = useSplitStore.getState;
  const { play } = useHttpsStore.getState();
  const accept = vi.fn(async () => true);
  const install = vi.fn(async () => true);

  await host().start();
  await host().setEnabled(false);
  await self().load();
  expect(self()).toMatchObject({ enabled: false, id: null });
  host().openDialog("add-server", "window");
  const gameId = (await host().startCouch("2"))!;
  host().openCouchInvite(gameId);
  expect(host().dialog).toBeNull();

  const enabling = self().change(true);
  expect(await self().change(true)).toBe(false);
  expect(await enabling).toBe(true);
  const friendId = self().id!;
  expect(friendId).toBeTruthy();
  expect(host().status?.friends.some((f) => f.id === friendId)).toBe(false);
  const target = { gameId, friendId };
  expect(sameTarget(target, { gameId })).toBe(false);
  host().openCouchInvite(gameId);
  expect(host().dialog).toEqual({ inviteTo: gameId });
  expect(await host().inviteWeb(gameId, friendId)).toBe(false);
  expect(await play({ gameId, friendId: host().status!.host_id }, install, accept)).toBe(false);
  expect(accept).not.toHaveBeenCalled();
  expect(await play(target, install)).toBe(false);
  expect(await play(target, install, async () => false)).toBe(false);
  expect(install).not.toHaveBeenCalled();
  expect(await play(target, install, () => self().change(false))).toBe(false);
  expect(install).not.toHaveBeenCalled();
  await self().change(true);
  expect(await play(target, async () => false, accept)).toBe(false);
  expect(calls).not.toHaveBeenCalledWith("web_open_self", target);

  expect(await play(target, install, accept)).toBe(true);
  expect(install).toHaveBeenCalledOnce();
  expect(calls).toHaveBeenCalledWith("web_open_self", target);
  expect(await host().stopWeb(gameId)).toBe(true);
  expect(await play(target, install, accept)).toBe(false);
  expect(host().dialog).toBeNull();

  host().openDialog("add-server", "window");
  await useCouchStore.getState().refresh();
  useCouchStore.getState().choose("3");
  await useStreamStore.getState().customize(null, { fps: "60" });
  split().begin();
  split().assign(0, host().status!.friends[0]!.id);
  expect(split().guests).toEqual([""]);
  split().assign(0, friendId);
  expect(await split().capture()).toBe(true);
  expect(await split().start(accept)).toBe(true);
  const game = host().status!.web_games.find((g) => g.couch === "split")!;
  expect(game).toMatchObject({ fps: "60", split_guests: [friendId] });
  const next = { gameId: game.id, friendId };
  expect(await play(next, install, accept)).toBe(true);
  expect(calls).toHaveBeenCalledWith("web_open_self", next);
  expect(install).toHaveBeenCalledOnce();
  await self().change(false);
  expect(await play(next, install, accept)).toBe(false);
  expect(host().status!.enabled).toBe(false);
  expect(calls.mock.calls.filter(([name]) => name === "web_open_self")).toHaveLength(2);
  expect(calls.mock.calls.some(([name]) => name === "web_open_local" || name === "web_invite" || name === "web_open")).toBe(false);
});

it("gibt für fremde Split-Plätze und Browser-Spiele keinen Relay-Test frei", async () => {
  const { invoke } = fakePlatform();
  const friendId = await invoke("set_self_invite_enabled", { enabled: true });
  await invoke("web_share", { name: "Browser-Spiel", address: "5173" });
  await expect(invoke("web_open_self", { gameId: "5173", friendId })).rejects.toMatchObject({ kind: "invalid" });
  const { friends } = (await invoke("host_status")) as HostStatus;
  const layout = { width: 640, height: 480, guests: [friends[0]!.id], regions: [[320, 0, 320, 480]] };
  await invoke("couch_split", { windowId: "3", layout, resolution: "p720", fps: "15" });
  const { web_games } = (await invoke("host_status")) as HostStatus;
  const gameId = web_games.find((g) => g.couch === "split")!.id;
  await expect(invoke("web_open_self", { gameId, friendId })).rejects.toMatchObject({ kind: "invalid" });
});
