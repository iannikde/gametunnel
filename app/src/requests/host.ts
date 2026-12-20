// Befehle für die Rolle „Hosten“.
import { request } from "./client";
import type { FriendView } from "./generated/FriendView";
import type { HostStatus } from "./generated/HostStatus";
import type { PathSnapshot } from "./generated/PathSnapshot";
import type { PortSpec } from "./generated/PortSpec";
import type { ServerInfo } from "./generated/ServerInfo";
import type { ServerStatus } from "./generated/ServerStatus";

export type { FriendView, HostStatus, PathSnapshot, PortSpec, ServerInfo, ServerStatus };

export interface NewServer {
  profileId: string;
  name?: string;
  /** Nur für eigene Server, z. B. "tcp:25565, udp:2456-2457". */
  ports?: string;
}

export const getHostStatus = () => request<HostStatus>("host_status");
export const setHostingEnabled = (enabled: boolean) => request<null>("host_set_enabled", { enabled });
export const setHostPassword = (password: string) => request<null>("host_set_password", { password });
export const setTargetIp = (ip: string | null) => request<null>("host_set_target_ip", { ip });
export const addServer = (server: NewServer) => request<null>("host_add_server", { ...server });
export const removeServer = (id: string) => request<null>("host_remove_server", { id });
export const removeFriend = (id: string) => request<null>("host_remove_friend", { id });
export const detectServers = () => request<string[]>("host_detect_servers");
export const copyInvite = () => request<null>("copy_invite");
