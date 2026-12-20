// Request-Hülle: Jeder Aufruf liefert [data, error] und wirft nie.
// Die Plattform (Tauri oder die Vorschau im Browser) wird einmal beim Start
// über configureRequests eingerichtet.
import type { CommandError } from "./generated/CommandError";

/** Fehler eines Aufrufs: vom Backend oder, bei "ipc", die Verbindung zur App selbst. */
export type RequestError = CommandError | { kind: "ipc"; message: string };
export type Result<T> = [T, null] | [null, RequestError];

export type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
export type Listen = (event: string, handler: (payload: unknown) => void) => Promise<() => void>;

export interface Platform {
  invoke: Invoke;
  listen: Listen;
}

let platform: Platform | null = null;

export function configureRequests(next: Platform): void {
  platform = next;
}

export async function request<T>(command: string, args?: Record<string, unknown>): Promise<Result<T>> {
  if (!platform) {
    return [null, { kind: "ipc", message: "Die Verbindung zur App ist nicht eingerichtet." }];
  }
  try {
    return [(await platform.invoke(command, args)) as T, null];
  } catch (error) {
    return [null, toRequestError(error)];
  }
}

/** Hört auf ein Ereignis der App. Liefert die Abbestell-Funktion. */
export async function subscribe<T>(event: string, handler: (payload: T) => void): Promise<() => void> {
  if (!platform) return () => {};
  try {
    return await platform.listen(event, (payload) => handler(payload as T));
  } catch {
    return () => {};
  }
}

const COMMAND_ERROR_KINDS: ReadonlySet<string> = new Set(["invalid", "not_found", "failed"]);

function isCommandError(error: unknown): error is CommandError {
  if (typeof error !== "object" || error === null) return false;
  const { kind, message } = error as Record<string, unknown>;
  return typeof kind === "string" && COMMAND_ERROR_KINDS.has(kind) && typeof message === "string";
}

function toRequestError(error: unknown): RequestError {
  if (isCommandError(error)) return error;
  const detail = typeof error === "string" ? error : error instanceof Error ? error.message : "unbekannter Fehler";
  return { kind: "ipc", message: `Die App antwortet nicht (${detail}). Bitte GameTunnel neu starten.` };
}
