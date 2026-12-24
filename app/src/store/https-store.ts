// Die Zustimmung gilt für den lokalen Zertifikatsspeicher. Einladungen allein ändern ihn nie.
import { create } from "zustand";

import { httpsStatus, installHttps, openLocalWebGame, openWebGame, removeHttps, type HttpsStatus } from "../requests/web";
import { openSelfGame } from "../requests/self-invite";
import { activeGame, useFriendStore, type Invitation } from "./friend-store";
import { canTestCouch, useHostStore } from "./host-store";
import { useSelfInviteStore } from "./self-invite-store";

export type HttpsAction = "install" | "renew" | "remove";
type Consent = (action: HttpsAction) => Promise<boolean>;
export type WebTarget = Invitation | { gameId: string; friendId?: string };

function isAvailable(target: WebTarget) {
  if ("inviteId" in target) return !!activeGame(useFriendStore.getState().status, target);
  const game = useHostStore.getState().status?.web_games.find((item) => item.id === target.gameId);
  if (!game) return false;
  if (!("friendId" in target)) return !game.couch || game.couch === "pong";
  const { id, busy } = useSelfInviteStore.getState();
  return !busy && target.friendId === id && canTestCouch(game, id);
}

export function sameTarget(a: WebTarget | null, b: WebTarget) {
  if (!a) return false;
  if ("gameId" in b) return "gameId" in a && a.gameId === b.gameId && a.friendId === b.friendId;
  return "inviteId" in a && a.hostId === b.hostId && a.inviteId === b.inviteId;
}

interface HttpsState {
  status: HttpsStatus | null;
  busy: boolean;
  error: string | null;
  failed: WebTarget | null;
  opening: WebTarget | null;
  refresh: () => Promise<boolean>;
  configure: (action: HttpsAction, confirm: Consent) => Promise<boolean>;
  play: (target: WebTarget, confirmInstall: Consent, acceptSelf?: () => Promise<boolean>) => Promise<boolean>;
  dismissError: () => void;
}

export const useHttpsStore = create<HttpsState>()((set, get) => {
  async function check() {
    const [status, error] = await httpsStatus();
    set({ status, error: error?.message ?? null });
    return !error;
  }

  async function configure(action: HttpsAction, confirm: Consent, target?: WebTarget) {
    const { status } = get();
    if (action === "install" && status !== "missing") return false;
    if (action === "renew" && status !== "renew") return false;
    if (action === "remove" && status !== "ready" && status !== "renew") return false;
    if (!(await confirm(action)) || (target && !isAvailable(target))) return false;
    const [, error] = await (action === "remove" ? removeHttps() : installHttps());
    if (error) {
      set({ error: error.message });
      return false;
    }
    set({ status: action === "remove" ? "missing" : "ready" });
    return true;
  }

  async function run(action: () => Promise<boolean>, target: WebTarget | null = null) {
    if (get().busy) return false;
    set({ busy: true, error: null, failed: null, opening: target });
    const ok = await action();
    set({ busy: false, failed: get().error ? target : null, opening: null });
    return ok;
  }

  return {
    status: null,
    busy: false,
    error: null,
    failed: null,
    opening: null,
    dismissError: () => set({ error: null, failed: null }),
    refresh: () => run(check),
    configure: (action, confirm) => run(() => configure(action, confirm)),
    play: (target, confirmInstall, acceptSelf) =>
      run(async () => {
        if ("friendId" in target && (!isAvailable(target) || !(await acceptSelf?.()))) return false;
        if (!isAvailable(target) || !(await check()) || !isAvailable(target)) return false;
        const { status } = get();
        if (status === "unsupported" || !status) return false;
        if (status !== "ready" && !(await configure(status === "renew" ? "renew" : "install", confirmInstall, target))) return false;
        if (!isAvailable(target)) return false;
        const [, error] = await ("inviteId" in target
          ? openWebGame(target.hostId, target.inviteId)
          : target.friendId
            ? openSelfGame(target.gameId, target.friendId)
            : openLocalWebGame(target.gameId));
        if (error) {
          set({ error: error.message });
          return false;
        }
        if ("inviteId" in target) {
          const friend = useFriendStore.getState();
          friend.acknowledge(target);
          friend.selectHost(target.hostId);
        }
        return true;
      }, target),
  };
});
