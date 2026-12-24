// Die Fensterauswahl gehört ausschließlich dem Host. Kennungen gelten für eine Auswahl.
import { request } from "./client";
import type { CouchOptions } from "./generated/CouchOptions";
import type { CouchPreview } from "./generated/CouchPreview";
import type { DriverResult } from "./generated/DriverResult";
import type { StreamFps } from "./generated/StreamFps";
import type { StreamResolution } from "./generated/StreamResolution";
import type { StreamSettings } from "./generated/StreamSettings";
import type { SplitLayout } from "./generated/SplitLayout";

export type { CouchOptions, CouchPreview, DriverResult, SplitLayout, StreamFps, StreamResolution, StreamSettings };

export const couchOptions = () => request<CouchOptions>("couch_options");
export const installDriver = () => request<DriverResult>("couch_install_driver");
export const couchStart = (windowId: string | null, audio: boolean, resolution: StreamResolution, fps: StreamFps) =>
  request<null>("couch_start", { windowId, audio, resolution, fps });
export const couchPreview = (windowId: string) => request<CouchPreview>("couch_preview", { windowId });
export const couchSplit = (windowId: string, layout: SplitLayout, audio: boolean, resolution: StreamResolution, fps: StreamFps) =>
  request<null>("couch_split", { windowId, layout, audio, resolution, fps });
export const streamSettings = () => request<StreamSettings>("stream_settings");
export const couchQuality = (gameId: string | null, { resolution, fps }: StreamSettings) =>
  request<null>("couch_quality", { gameId, resolution, fps });
export const couchPause = (gameId: string, paused: boolean) => request<null>("couch_pause", { gameId, paused });
export const couchStatus = (gameId: string) => request<string>("couch_status", { gameId });
export const openDriverPage = () => request<null>("couch_driver");
