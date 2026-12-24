import { request } from "./client";

export const selfInviteId = () => request<string | null>("self_invite_id");
export const setSelfInviteEnabled = (enabled: boolean) => request<string | null>("set_self_invite_enabled", { enabled });
export const openSelfGame = (gameId: string, friendId: string) => request<null>("web_open_self", { gameId, friendId });
