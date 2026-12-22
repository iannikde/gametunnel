import { expect, it, vi } from "vitest";

import { configureRequests } from "../requests/client";
import type { SplitLayout } from "../requests/couch";
import { activeGame, useFriendStore } from "../store/friend-store";
import { useHostStore } from "../store/host-store";
import { useHttpsStore } from "../store/https-store";
import { fakePlatform } from "./fake-backend";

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
  expect(joining().invitations).toEqual([]);
  hosting().openCouchInvite(first);
  expect(await hosting().inviteWeb(first, guest.id)).toBe(true);
  const invite = joining().invitations[0]!;
  expect(opens()).toHaveLength(0);
  expect(await play(invite, consent)).toBe(true);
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
    regions: [
      [0, 0, 640, 720],
      [640, 0, 640, 720],
    ],
    host_view: false,
  };
  expect(await hosting().startSplit("3", layout, false)).toBe(true);
  const second = hosting().status!.web_games.find((game) => game.couch === "split")!.id;
  expect(second).not.toBe(first);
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
