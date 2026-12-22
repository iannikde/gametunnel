import { request } from "./client";

export const showPeerVersions = () => request<boolean>("show_peer_versions");
export const setShowPeerVersions = (enabled: boolean) => request<null>("set_show_peer_versions", { enabled });
