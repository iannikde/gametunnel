// Die Fensterauswahl gehört ausschließlich dem Host. Kennungen gelten für eine Auswahl.
import { request } from "./client";
import type { CouchOptions } from "./generated/CouchOptions";
import type { CouchPreview } from "./generated/CouchPreview";
import type { SplitLayout } from "./generated/SplitLayout";

export type { CouchOptions, CouchPreview, SplitLayout };

export const couchOptions = () => request<CouchOptions>("couch_options");
export const couchStart = (windowId: string | null) => request<null>("couch_start", { windowId });
export const couchPreview = (windowId: string) => request<CouchPreview>("couch_preview", { windowId });
export const couchSplit = (windowId: string, layout: SplitLayout) => request<null>("couch_split", { windowId, layout });
export const couchStatus = (gameId: string) => request<string>("couch_status", { gameId });
export const openDriverPage = () => request<null>("couch_driver");
