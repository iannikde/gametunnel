// Eine gemeinsame Freundesliste für beide Rollen. Dieselbe Person kann bei dir
// mitspielen (`guest`), dich zu sich einladen (`host`) oder beides.
import type { FriendStatus, HostView } from "../requests/friend";
import type { FriendView, HostStatus } from "../requests/host";

export interface Contact {
  id: string;
  name: string;
  /** Darf mit deiner Einladung bei dir mitspielen. */
  guest: FriendView | null;
  /** Hat dich eingeladen. */
  host: HostView | null;
}

export function isConnected(host: HostView | null) {
  return host?.state.kind === "online" || host?.state.kind === "present";
}

/** Online heißt: GameTunnel ist bei dieser Person offen. Hosten muss dafür niemand. */
export function isOnline({ guest, host }: Contact) {
  return !!guest?.online || isConnected(host);
}

export function contacts(hosting: HostStatus | null, joining: FriendStatus | null): Contact[] {
  const hosts = new Map(joining?.hosts.map((host) => [host.id, host]));
  const guests = hosting?.friends ?? [];
  const known = new Set(guests.map((guest) => guest.id));
  return [
    ...guests.map((guest) => ({ id: guest.id, name: guest.name, guest, host: hosts.get(guest.id) ?? null })),
    ...[...hosts.values()].filter((host) => !known.has(host.id)).map((host) => ({ id: host.id, name: host.name, guest: null, host })),
  ].sort((a, b) => Number(isOnline(b)) - Number(isOnline(a)) || a.name.localeCompare(b.name, "de"));
}
