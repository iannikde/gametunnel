import { describe, expect, it } from "vitest";

import { displayName, formatPath, formatPorts, passwordReason, peerVersion, sessionStatus, shortId } from "./format";

describe("format", () => {
  it("unterscheidet gleichnamige Mitspieler vor dem Einladen", () => {
    const first = { id: "host1234", name: "Max" };
    const other = { id: "host5678", name: "Max" };
    expect(displayName(first, [first])).toBe("Max");
    expect(displayName(first, [first, other])).toBe("Max (…1234)");
    expect(displayName(other, [first, other])).toBe("Max (…5678)");
  });

  it("zeigt die vollständige Version nur auf Wunsch und nur für verbundene Kontakte", () => {
    const version = "0.3.1-experimental.2";
    const friend = { online: true, app_version: version };
    const host = { state: { kind: "online" as const }, app_version: "0.4.0" };
    for (const contact of [friend, host]) {
      expect(peerVersion(contact, false)).toBeNull();
      expect(peerVersion(contact, true)).toBe(contact.app_version);
      expect(peerVersion({ ...contact, app_version: null }, true)).toBeNull();
    }
    expect(peerVersion({ ...friend, online: false }, true)).toBeNull();
    expect(peerVersion({ ...host, state: { kind: "connecting" } }, true)).toBeNull();
    expect(peerVersion({ ...host, state: { kind: "offline", reason: "Getrennt" } }, true)).toBeNull();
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
