import { describe, expect, it } from "vitest";

import type { ServerView } from "../requests/friend";
import type { PortSpec } from "../requests/generated/PortSpec";
import { joinGuide } from "./join-guide";

const host = { loopback: "127.0.0.9" };
const tcp = (port: number): PortSpec => ({ protocol: "tcp", port });
const udp = (port: number): PortSpec => ({ protocol: "udp", port });

function server(profile_id: string, first: PortSpec, ...rest: PortSpec[]): Pick<ServerView, "profile_id" | "ports" | "address"> {
  return { profile_id, ports: [first, ...rest], address: `${host.loopback}:${first.port}` };
}

describe("Beitritt mit den Spielprofilen aus 0.1", () => {
  it.each([
    [server("satisfactory", udp(7777), tcp(7777), tcp(8888)), "7777", "Adresse"],
    [server("terraria", tcp(7777)), "7777", "Adresse"],
    [server("zomboid", udp(16261), udp(16262)), "16261", "IP"],
  ] as const)("trennt Adresse und Spielport für %j", (view, port, field) => {
    const guide = joinGuide(host, view);
    expect(guide).toMatchObject({ address: host.loopback, port, field });
    expect(guide.combined).toBeUndefined();
    expect(guide.saved).toBeTruthy();
  });

  it.each([
    [server("minecraft", tcp(25565)), "127.0.0.9:25565", "Serveradresse"],
    [server("factorio", udp(34197)), "127.0.0.9:34197", "Adresse"],
    [server("valheim", udp(2456), udp(2457)), "127.0.0.9:2456", "Adresse"],
  ] as const)("kopiert beides in einem Schritt für %j", (view, address, field) => {
    const guide = joinGuide(host, view);
    expect(guide).toMatchObject({ address, port: null, field });
    expect(guide.combined).toBeUndefined();
  });

  it("verwendet auch bei anderer Portnummer die lokale Adresse und Anleitung", () => {
    const remote = { ...server("minecraft", tcp(25600)), address: "example.org:25565", hint: "Fremder Hinweis" };
    const guide = joinGuide({ loopback: "127.0.0.1" }, remote);
    expect(guide.address).toBe("127.0.0.1:25600");
    expect(guide.path).toBe("Mehrspieler → Server hinzufügen");
    expect(guide.note).not.toContain(remote.hint);
  });

  it("verweist bei Valheim mit Crossplay auf den Beitrittscode", () => {
    expect(joinGuide(host, server("valheim", udp(2456))).note).toMatch(/Crossplay.*Beitrittscode/);
  });

  it.each(["custom", "unbekannt"])("bietet für %s beide Eingabeformen an", (profile) => {
    const guide = joinGuide(host, server(profile, tcp(54321), udp(54322)));
    expect(guide).toMatchObject({ address: host.loopback, port: "54321", combined: "127.0.0.9:54321" });
  });

  it("erfindet bei einem unvollständigen Profil keine Portnummer", () => {
    const guide = joinGuide(host, { profile_id: "custom", ports: [], address: host.loopback });
    expect(guide.address).toBe(host.loopback);
    expect(guide.port).toBeNull();
    expect(guide.combined).toBeUndefined();
  });
});
