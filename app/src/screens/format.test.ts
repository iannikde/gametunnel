import { describe, expect, it } from "vitest";

import type { HostView } from "../requests/friend";
import type { FriendView } from "../requests/host";
import { contactStatus, displayName, formatPath, formatPorts, passwordReason, peerVersion, sessionStatus, shortId } from "./format";

const guest: FriendView = { id: "max", name: "Max", online: true, web_supported: true, path: null, app_version: null };
const host: HostView = {
  id: "max",
  name: "Max",
  state: { kind: "online" },
  loopback: "127.0.0.2",
  loopback_fallback: false,
  path: null,
  app_version: null,
  servers: [],
  web_invites: [],
};

describe("format", () => {
  it("zeigt in der Freundesliste, wer da ist, egal wer wen eingeladen hat", () => {
    const label = (g: FriendView | null, state: HostView["state"] | null) =>
      contactStatus({ id: "max", name: "Max", guest: g, host: state && { ...host, state } }).label;
    const away: FriendView = { ...guest, online: false };
    expect(label(guest, null)).toBe("online");
    expect(label(null, { kind: "present" })).toBe("online");
    expect(label(away, { kind: "present" })).toBe("online");
    expect(label(away, { kind: "online" })).toBe("online · hostet gerade");
    expect(label(guest, { kind: "needs_password", reason: "Passwort nötig" })).toBe("online");
    expect(label(null, { kind: "needs_password", reason: "Passwort nötig" })).toBe("Passwort nötig");
    expect(label(away, null)).toBe("offline");
    // Wiederholte Verbindungsversuche sollen in der Liste nicht flackern.
    expect(label(null, { kind: "connecting" })).toBe("offline");
    expect(label(null, { kind: "offline", reason: "Host antwortet nicht" })).toBe("offline");
  });

  it("unterscheidet gleichnamige Mitspieler vor dem Einladen", () => {
    const first = { id: "host1234", name: "Max" };
    const other = { id: "host5678", name: "Max" };
    expect(displayName(first, [first])).toBe("Max");
    expect(displayName(first, [first, other])).toBe("Max (…1234)");
    expect(displayName(other, [first, other])).toBe("Max (…5678)");
  });

  it("zeigt die vollständige Version nur auf Wunsch und nur für verbundene Kontakte", () => {
    const version = "0.3.1-experimental.2";
    const friend = { ...guest, app_version: version };
    const seen = (state: HostView["state"], app_version: string | null = "0.4.0") => ({
      guest: null,
      host: { ...host, state, app_version },
    });
    expect(peerVersion({ guest: friend, host: null }, false)).toBeNull();
    expect(peerVersion({ guest: friend, host: null }, true)).toBe(version);
    expect(peerVersion({ guest: { ...friend, app_version: null }, host: null }, true)).toBeNull();
    expect(peerVersion({ guest: { ...friend, online: false }, host: null }, true)).toBeNull();
    expect(peerVersion(seen({ kind: "online" }), false)).toBeNull();
    expect(peerVersion(seen({ kind: "online" }), true)).toBe("0.4.0");
    expect(peerVersion(seen({ kind: "present" }), true)).toBe("0.4.0");
    expect(peerVersion(seen({ kind: "online" }, null), true)).toBeNull();
    expect(peerVersion(seen({ kind: "connecting" }), true)).toBeNull();
    expect(peerVersion(seen({ kind: "offline", reason: "Getrennt" }), true)).toBeNull();
  });

  it("schreibt Ports wie im Spiel", () => {
    expect(
      formatPorts([
        { protocol: "udp", port: 7777 },
        { protocol: "tcp", port: 8888 },
      ]),
    ).toBe("UDP 7777 · TCP 8888");
  });

  it("nennt Weg und Antwortzeit", () => {
    expect(formatPath({ kind: "direct", remote: "1.2.3.4:5", rtt_ms: 12 })).toBe("direkt, 12 ms");
    expect(formatPath({ kind: "relay", remote: "https://relay", rtt_ms: null })).toBe("über Relay");
    expect(formatPath(null)).toBeNull();
  });

  it("kürzt lange IDs", () => {
    expect(shortId("4f45862b5bb41ec2c6fd4a67404f1bcd35c5df5cba6da840a88b517b74d76771")).toBe("4f45862b…d76771");
    expect(shortId("kurz")).toBe("kurz");
  });

  it("übersetzt Verbindungszustände", () => {
    expect(sessionStatus({ kind: "needs_password", reason: "Passwort falsch" }).label).toBe("Passwort nötig");
  });

  it("zeigt nur echte Passwort-Fehler am Feld", () => {
    expect(passwordReason("Passwort nötig")).toBeNull();
    expect(passwordReason("Passwort falsch")).toBe("Passwort falsch.");
  });
});
