// Darstellung von Werten aus dem Kern als deutscher Text.
import type { FriendView } from "../requests/generated/FriendView";
import type { HostView } from "../requests/generated/HostView";
import type { PathSnapshot } from "../requests/generated/PathSnapshot";
import type { PortSpec } from "../requests/generated/PortSpec";
import type { ServerStatus } from "../requests/generated/ServerStatus";
import type { SessionState } from "../requests/generated/SessionState";
import type { Tone } from "../ui/status-text";

export function formatPorts(ports: PortSpec[]): string {
  return ports.map((p) => `${p.protocol.toUpperCase()} ${p.port}`).join(" · ");
}

export function formatPath(path: PathSnapshot | null): string | null {
  if (!path) return null;
  const way = path.kind === "direct" ? "direkt" : path.kind === "relay" ? "über Relay" : "Weg unbekannt";
  return path.rtt_ms === null ? way : `${way}, ${path.rtt_ms} ms`;
}

/** Erste und letzte Zeichen einer langen ID. */
export function shortId(id: string): string {
  return id.length > 20 ? `${id.slice(0, 8)}…${id.slice(-6)}` : id;
}

type Contact = { id: string; name: string };

function contactName(host: Contact) {
  return host.name.length >= 8 && host.id.startsWith(host.name) ? "Neuer Kontakt" : host.name;
}

export function displayName(host: Contact, hosts: Contact[]) {
  const name = contactName(host);
  const duplicate = hosts.some((other) => other.id !== host.id && contactName(other) === name);
  return duplicate ? `${name} (…${host.id.slice(-4)})` : name;
}

type Peer = Pick<FriendView, "online" | "app_version"> | Pick<HostView, "state" | "app_version">;

export function peerVersion(peer: Peer, showVersions: boolean): string | null {
  const online = "online" in peer ? peer.online : peer.state.kind === "online";
  return showVersions && online ? peer.app_version : null;
}

export function serverStatus(status: ServerStatus): { tone: Tone; label: string } {
  switch (status) {
    case "online":
      return { tone: "success", label: "läuft" };
    case "offline":
      return { tone: "muted", label: "aus" };
    case "unknown":
      return { tone: "muted", label: "Status unbekannt" };
  }
}

export function sessionStatus(state: SessionState): { tone: Tone; label: string } {
  switch (state.kind) {
    case "online":
      return { tone: "success", label: "verbunden" };
    case "connecting":
      return { tone: "warning", label: "verbinde …" };
    case "offline":
      return { tone: "muted", label: "nicht erreichbar" };
    case "needs_password":
      return { tone: "warning", label: "Passwort nötig" };
    case "blocked":
      return { tone: "danger", label: "abgewiesen" };
  }
}

/** Text des Kerns (DenyReason::PasswordRequired), wenn noch kein Passwort versucht wurde. */
const PASSWORD_REQUIRED = "Passwort nötig";

/** Grund als Fehlertext am Passwortfeld, außer beim ersten Nachfragen (steht schon im Status). */
export function passwordReason(reason: string): string | null {
  return reason === PASSWORD_REQUIRED ? null : `${reason}.`;
}
