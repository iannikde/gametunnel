// Updates laufen vollständig in der Desktop-App.
import { request } from "./client";
import type { UpdateInfo } from "./generated/UpdateInfo";

export type { UpdateInfo };

export const updatesEnabled = () => request<boolean>("updates_enabled");
export const checkUpdate = () => request<UpdateInfo | null>("check_update");
export const installUpdate = (version: string, confirmMajor: boolean, confirmConnections: boolean) =>
  request<null>("install_update", { version, confirmMajor, confirmConnections });
