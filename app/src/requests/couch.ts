// Die Fensterauswahl gehört ausschließlich dem Host. Kennungen gelten für eine Auswahl.
import { request } from "./client";
import type { CouchOptions } from "./generated/CouchOptions";

export type { CouchOptions };

export const couchOptions = () => request<CouchOptions>("couch_options");
export const couchStart = (windowId: string | null) => request<null>("couch_start", { windowId });
export const couchStatus = (gameId: string) => request<string>("couch_status", { gameId });
export const openDriverPage = () => request<null>("couch_driver");
