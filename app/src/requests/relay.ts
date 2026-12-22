import { request } from "./client";
import type { RelayView } from "./generated/RelayView";

export const relayStatus = () => request<RelayView>("relay_status");
export const relayConnect = (url: string) => request<RelayView>("relay_connect", { url });
export const relayDisconnect = () => request<RelayView>("relay_disconnect");
