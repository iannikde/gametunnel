// Befehle für die Rolle „Mitspielen“.
import { request } from "./client";
import type { FriendStatus } from "./generated/FriendStatus";
import type { HostView } from "./generated/HostView";
import type { ServerView } from "./generated/ServerView";
import type { SessionState } from "./generated/SessionState";

export type { FriendStatus, HostView, ServerView, SessionState };

export const getFriendStatus = () => request<FriendStatus>("friend_status");
/** `text` darf die ID, der Link oder der ganze Einladungstext sein. Liefert die Host-ID. */
export const addHost = (text: string, password: string | null) => request<string>("friend_add_host", { text, password });
export const removeHost = (id: string) => request<null>("friend_remove_host", { id });
export const factorioAvailable = () => request<boolean>("factorio_available");
export const startFactorio = (hostId: string, serverId: string) => request<null>("start_factorio", { hostId, serverId });
