// Die Fensterauswahl gehört ausschließlich dem Host. Kennungen gelten für eine Auswahl.
import { request } from "./client";
import type { CouchOptions } from "./generated/CouchOptions";
import type { CouchPreview } from "./generated/CouchPreview";
import type { DriverResult } from "./generated/DriverResult";
import type { SplitLayout } from "./generated/SplitLayout";

export type { CouchOptions, CouchPreview, DriverResult, SplitLayout };

export const couchOptions = () => request<CouchOptions>("couch_options");
export const installDriver = () => request<DriverResult>("couch_install_driver");
export const couchStart = (windowId: string | null, audio: boolean) => request<null>("couch_start", { windowId, audio });
export const couchPreview = (windowId: string) => request<CouchPreview>("couch_preview", { windowId });
export const couchSplit = (windowId: string, layout: SplitLayout, audio: boolean) =>
  request<null>("couch_split", { windowId, layout, audio });
export const couchStatus = (gameId: string) => request<string>("couch_status", { gameId });
export const openDriverPage = () => request<null>("couch_driver");
