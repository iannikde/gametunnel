// Die Fensterauswahl gehört ausschließlich dem Host. Kennungen gelten für eine Auswahl.
import { request } from "./client";
import type { CouchOptions } from "./generated/CouchOptions";
import type { CouchPreview } from "./generated/CouchPreview";
import type { DriverResult } from "./generated/DriverResult";
import type { StreamFps } from "./generated/StreamFps";
import type { StreamResolution } from "./generated/StreamResolution";
import type { SplitLayout } from "./generated/SplitLayout";

export type { CouchOptions, CouchPreview, DriverResult, SplitLayout, StreamFps, StreamResolution };

export const couchOptions = () => request<CouchOptions>("couch_options");
export const installDriver = () => request<DriverResult>("couch_install_driver");
export const couchStart = (windowId: string | null, audio: boolean, resolution: StreamResolution, fps: StreamFps) =>
  request<null>("couch_start", { windowId, audio, resolution, fps });
export const couchPreview = (windowId: string) => request<CouchPreview>("couch_preview", { windowId });
export const couchSplit = (windowId: string, layout: SplitLayout, audio: boolean, resolution: StreamResolution, fps: StreamFps) =>
  request<null>("couch_split", { windowId, layout, audio, resolution, fps });
export const couchResolution = (gameId: string, resolution: StreamResolution) => request<null>("couch_resolution", { gameId, resolution });
export const couchFps = (gameId: string, fps: StreamFps) => request<null>("set_couch_fps", { gameId, fps });
export const couchStatus = (gameId: string) => request<string>("couch_status", { gameId });
export const openDriverPage = () => request<null>("couch_driver");
