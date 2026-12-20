import type { HostView, ServerView } from "../requests/friend";

export interface JoinGuide {
  path: string;
  field: string;
  /** Genau der Text für das Adressfeld des Spiels. */
  address: string;
  /** Nur bei einem eigenen Eingabefeld für den Port. */
  port: string | null;
  /** Alternative für Spiele, deren Eingabemaske wir nicht kennen. */
  combined?: string;
  note: string | null;
  saved: string | null;
}

/** Auch für Hosts ab 0.1 gelten die lokalen Anleitungen und die lokale Adresse. */
export function joinGuide(host: Pick<HostView, "loopback">, server: Pick<ServerView, "profile_id" | "ports" | "address">): JoinGuide {
  // Das Spiel erwartet den ersten Port des Profils, keine zusätzlichen Abfrageports.
  const gamePort = server.ports[0]?.port;
  const port = gamePort ? String(gamePort) : null;
  const separate = { address: host.loopback, port };
  const single = { address: port ? `${host.loopback}:${port}` : host.loopback, port: null };

  switch (server.profile_id) {
    case "satisfactory":
      return {
        ...separate,
        path: "Server-Manager → Server hinzufügen",
        field: "Adresse",
        note: null,
        saved: "Im Server-Manager den gespeicherten Server auswählen und dem Spiel beitreten.",
      };
    case "minecraft":
      return {
        ...single,
        path: "Mehrspieler → Server hinzufügen",
        field: "Serveradresse",
        note: "Der Servername ist frei wählbar.",
        saved: "Unter „Mehrspieler“ den Server auswählen und auf „Server beitreten“ klicken.",
      };
    case "factorio":
      return {
        ...single,
        path: "Mehrspieler → Mit Adresse verbinden",
        field: "Adresse",
        note: null,
        saved: null,
      };
    case "valheim":
      return {
        ...single,
        path: "Spiel beitreten → Server hinzufügen",
        field: "Adresse",
        note: "Die Adresse funktioniert nur mit Steam. Bei Crossplay den Beitrittscode aus Valheim verwenden.",
        saved: "Unter „Spiel beitreten“ den gespeicherten Server auswählen.",
      };
    case "terraria":
      return {
        ...separate,
        path: "Mehrspieler → Beitreten → Server hinzufügen",
        field: "Adresse",
        note: "In älteren Versionen „Über IP beitreten“ wählen.",
        saved: "Den gespeicherten Server in der Mehrspielerliste auswählen.",
      };
    case "zomboid":
      return {
        ...separate,
        path: "Beitreten → Favoriten → Server hinzufügen",
        field: "IP",
        note: "Das Spielkonto direkt in Project Zomboid einrichten.",
        saved: "Unter „Favoriten“ den gespeicherten Server auswählen.",
      };
    default:
      return {
        ...separate,
        ...(port && { combined: single.address }),
        path: "Mehrspielermenü des Spiels",
        field: "Adresse",
        note: port ? "Bei nur einem Eingabefeld die Adresse mit Port kopieren." : null,
        saved: null,
      };
  }
}
