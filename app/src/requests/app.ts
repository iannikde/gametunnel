// Befehle rund um die App selbst.
import { request } from "./client";
import type { AppInfo } from "./generated/AppInfo";
import type { GameProfile } from "./generated/GameProfile";

export type { AppInfo, GameProfile };

export const getAppInfo = () => request<AppInfo>("app_info");
export const getProfiles = () => request<GameProfile[]>("profiles");
export const setName = (name: string) => request<null>("set_name", { name });
export const copyText = (text: string) => request<null>("copy_text", { text });
export const takeInvite = () => request<string | null>("take_invite");
export const openConfigDir = () => request<null>("open_config_dir");
