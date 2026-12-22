// Koordinaten beziehen sich auf das Originalfenster, unabhängig von der angezeigten Vorschaugröße.
import type { CouchPreview, SplitLayout } from "../requests/couch";
import type { FriendView, HostStatus } from "../requests/host";

export type Region = SplitLayout["regions"][number];
export type Preset = "vertical" | "horizontal" | "grid";
export type Point = { x: number; y: number };
type Size = Pick<CouchPreview, "width" | "height">;

export const MIN_EDGE = 32;

export function eligibleGuest(friend: FriendView) {
  return friend.online && friend.web_supported;
}

export function splitGuestsReady(host: HostStatus | null, guests: string[]) {
  return (
    !!host?.enabled &&
    guests.length >= 1 &&
    guests.length <= 3 &&
    new Set(guests).size === guests.length &&
    guests.every((id) => id !== host.host_id && host.friends.some((friend) => friend.id === id && eligibleGuest(friend)))
  );
}

export function presetRegions(size: Size, count: number, preset: Preset): Region[] {
  const columns = preset === "vertical" ? count : preset === "grid" ? 2 : 1;
  const rows = Math.ceil(count / columns);
  // Bei ungerader Auflösung teilen sich Nachbarn dieselbe gerundete Kante.
  const x = (n: number) => Math.round((size.width * n) / columns);
  const y = (n: number) => Math.round((size.height * n) / rows);
  return Array.from({ length: count }, (_, i): Region => {
    const col = i % columns;
    const row = Math.floor(i / columns);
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
  return conflict < 0 ? null : `Der Bereich überschneidet sich mit Platz ${conflict + 1}. Zeichne ihn kleiner oder lösche alle Bereiche.`;
}

export function completeRegions(size: Size, regions: (Region | null)[]): regions is Region[] {
  return regions.length >= 2 && regions.length <= 4 && regions.every((region, i) => region && !regionProblem(size, regions, i, region));
}
