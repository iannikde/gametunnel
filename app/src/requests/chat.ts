// Nur der geöffnete Chat lädt Nachrichten. Das Ereignis enthält keine Texte.
import { request, subscribe } from "./client";
import type { ChatChanged } from "./generated/ChatChanged";
import type { ChatView } from "./generated/ChatView";

export type { ChatChanged, ChatView };

export const chatStatus = (id: string) => request<ChatView>("chat_status", { id });
export const chatSend = (id: string, text: string) => request<ChatView>("chat_send", { id, text });
export const chatClear = (id: string) => request<ChatView>("chat_clear", { id });
export const chatDelete = (id: string, messageId: string) => request<ChatView>("chat_delete", { id, messageId });
export const onChatChanged = (handler: (change: ChatChanged) => void) => subscribe<ChatChanged>("chat-changed", handler);
