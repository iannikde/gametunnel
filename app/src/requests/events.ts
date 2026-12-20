// Ereignisse der App. Jede Funktion liefert die Abbestell-Funktion.
import { subscribe } from "./client";
import type { FriendStatus } from "./generated/FriendStatus";
import type { HostStatus } from "./generated/HostStatus";

export const onHostStatus = (handler: (status: HostStatus) => void) => subscribe<HostStatus>("host-status", handler);
export const onFriendStatus = (handler: (status: FriendStatus) => void) => subscribe<FriendStatus>("friend-status", handler);
/** Ein Einladungslink wurde geöffnet. Die ID holt takeInvite() ab. */
export const onInvite = (handler: () => void) => subscribe<null>("invite", () => handler());
export const onUpdateProgress = (handler: (percent: number) => void) => subscribe<number>("update-progress", handler);
