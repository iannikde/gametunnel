// Nur der geöffnete Chat lädt Nachrichten. Das Ereignis enthält keine Texte.
import { request, subscribe } from "./client";
import type { ChatChanged } from "./generated/ChatChanged";
import type { ChatView } from "./generated/ChatView";

export type { ChatChanged, ChatView };

export const chatStatus = (id: string) => request<ChatView>("chat_status", { id });
export const chatSend = (id: string, text: string) => request<ChatView>("chat_send", { id, text });
export const chatClear = (id: string) => request<ChatView>("chat_clear", { id });
export const chatDelete = (id: string, messageId: string) => request<ChatView>("chat_delete", { id, messageId });
export const chatProtect = (id: string, password: string) => request<ChatView>("chat_protect", { id, password });
export const chatUnlock = (id: string, password: string) => request<ChatView>("chat_unlock", { id, password });
export const chatLock = (id: string) => request<ChatView>("chat_lock", { id });
export const onChatChanged = (handler: (change: ChatChanged) => void) => subscribe<ChatChanged>("chat-changed", handler);
