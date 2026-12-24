// Koordinaten beziehen sich auf das Originalfenster, unabhängig von der angezeigten Vorschaugröße.
import type { CouchPreview, SplitLayout } from "../requests/couch";
import type { FriendView, HostStatus } from "../requests/host";

export type Region = NonNullable<SplitLayout["regions"][number]>;
export type Preset = "vertical" | "horizontal" | "grid";
export type Point = { x: number; y: number };
type Size = Pick<CouchPreview, "width" | "height">;
type GuestViews = { guests: string[]; fullGuests: string[] };

export const MIN_EDGE = 32;

export function eligibleGuest(friend: FriendView) {
  return friend.online && friend.web_supported;
}

export const SELF_NAME = "Ich (Relay-Test)";

// Einzig der eigene Testgast darf auch ohne aktives Hosten einen Platz belegen.
export function guestOptions(host: HostStatus, selfId: string | null): Pick<FriendView, "id" | "name">[] {
  const others = host.enabled ? host.friends.filter((f) => f.id !== host.host_id && eligibleGuest(f)) : [];
  return selfId && selfId !== host.host_id ? [{ id: selfId, name: SELF_NAME }, ...others] : others;
}

export function splitGuestsReady(host: HostStatus | null, guests: string[], selfId: string | null) {
  if (!host) return false;
  const options = guestOptions(host, selfId);
  return (
    guests.length >= 1 &&
    guests.length <= 3 &&
    new Set(guests).size === guests.length &&
    guests.every((id) => options.some((guest) => guest.id === id))
  );
}

export function needsRegion({ guests, fullGuests }: GuestViews, index: number) {
  const id = guests[index];
  return !!id && !fullGuests.includes(id);
}

export function presetRegions(size: Size, views: GuestViews, preset: Preset) {
  const count = views.guests.length + 1;
  const columns = preset === "vertical" ? count : preset === "grid" ? 2 : 1;
  const rows = Math.ceil(count / columns);
  // Bei ungerader Auflösung teilen sich Nachbarn dieselbe gerundete Kante.
  const x = (n: number) => Math.round((size.width * n) / columns);
  const y = (n: number) => Math.round((size.height * n) / rows);
  // Platz 1 bleibt im Raster frei. Die Liste enthält nur die Gäste ab Platz 2.
  return views.guests.map((_, i): Region | null => {
    if (!needsRegion(views, i)) return null;
    const col = (i + 1) % columns;
    const row = Math.floor((i + 1) / columns);
    return [x(col), y(row), x(col + 1) - x(col), y(row + 1) - y(row)];
  });
}

export function rectangle(a: Point, b: Point): Region {
  return [Math.min(a.x, b.x), Math.min(a.y, b.y), Math.abs(a.x - b.x), Math.abs(a.y - b.y)];
}

export function regionProblem(size: Size, regions: (Region | null)[], index: number, region: Region) {
  const [x, y, w, h] = region;
  if (!region.every(Number.isInteger) || x < 0 || y < 0 || x + w > size.width || y + h > size.height)
    return "Bleib beim Markieren im Spielfenster.";
  if (w < MIN_EDGE || h < MIN_EDGE) return `Der Bereich muss mindestens ${MIN_EDGE} Pixel breit und hoch sein.`;
  const conflict = regions.findIndex((other, i) => {
    if (i === index || !other) return false;
    const [left, top, width, height] = other;
    return x < left + width && x + w > left && y < top + height && y + h > top;
  });
  return conflict < 0 ? null : `Der Bereich überschneidet sich mit Platz ${conflict + 2}. Zeichne ihn kleiner oder lösche alle Bereiche.`;
}

export function completeRegions(size: Size, { guests, fullGuests }: GuestViews, regions: (Region | null)[]) {
  return (
    guests.length >= 1 &&
    guests.length <= 3 &&
    regions.length === guests.length &&
    fullGuests.every((id) => guests.includes(id)) &&
    new Set(fullGuests).size === fullGuests.length &&
    guests.every((id, i) => {
      const region = regions[i];
      return fullGuests.includes(id) ? region === null : !!region && !regionProblem(size, regions, i, region);
    })
  );
}
