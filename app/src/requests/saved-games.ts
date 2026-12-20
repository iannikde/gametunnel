/** Lokale Anzeigehilfe je eigener Identität. Keine Namen, Passwörter oder Einladungslinks. */
export interface SavedGame {
  hostId: string;
  serverId: string;
  target: string;
}

function isSavedGame(value: unknown): value is SavedGame {
  if (!value || typeof value !== "object") return false;
  return (
    "hostId" in value &&
    typeof value.hostId === "string" &&
    "serverId" in value &&
    typeof value.serverId === "string" &&
    "target" in value &&
    typeof value.target === "string"
  );
}

export function readSavedGames(owner: string): SavedGame[] {
  try {
    const data: unknown = JSON.parse(localStorage.getItem("saved-games:" + owner) ?? "[]");
    return Array.isArray(data) ? data.filter(isSavedGame) : [];
  } catch {
    return [];
  }
}

export function writeSavedGames(owner: string, games: SavedGame[]): boolean {
  try {
    const key = "saved-games:" + owner;
    if (games.length) localStorage.setItem(key, JSON.stringify(games));
    else localStorage.removeItem(key);
    return true;
  } catch {
    return false;
  }
}
