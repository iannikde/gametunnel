// Nur der Dienst kennt die Browseradresse und verwaltet das lokale Zertifikat.
import { request } from "./client";
import type { HttpsStatus } from "./generated/HttpsStatus";

export type { HttpsStatus };

export const detectWebGames = () => request<number[]>("web_detect");
export const shareWebGame = (name: string, address: string) => request<null>("web_share", { name, address });
export const stopWebGame = (gameId: string) => request<null>("web_stop", { gameId });
export const inviteToWebGame = (friendId: string, gameId: string) => request<null>("web_invite", { friendId, gameId });
export const httpsStatus = () => request<HttpsStatus>("web_https_status");
export const installHttps = () => request<null>("web_https_install");
export const removeHttps = () => request<null>("web_https_remove");
export const openWebGame = (hostId: string, inviteId: string) => request<null>("web_open", { hostId, inviteId });
export const openLocalWebGame = (gameId: string) => request<null>("web_open_local", { gameId });
