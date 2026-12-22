import { request } from "./client";

export const pongEnabled = () => request<boolean>("pong_enabled");
export const setPongEnabled = (enabled: boolean) => request<null>("set_pong_enabled", { enabled });
