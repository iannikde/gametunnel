// Updates laufen vollständig in der Desktop-App.
import { request } from "./client";
import type { UpdateCheck } from "./generated/UpdateCheck";
import type { UpdateInfo } from "./generated/UpdateInfo";

export type { UpdateCheck, UpdateInfo };

export const updatesEnabled = () => request<boolean>("updates_enabled");
export const experimentalUpdates = () => request<boolean>("experimental_updates");
export const setExperimentalUpdates = (enabled: boolean) => request<null>("set_experimental_updates", { enabled });
export const checkUpdate = () => request<UpdateCheck>("check_update");
export const installUpdate = (update: UpdateInfo, confirmConnections: boolean) =>
  request<null>("install_update", {
    version: update.version,
    confirmMajor: update.major,
    confirmExperimental: update.experimental,
    confirmConnections,
  });
