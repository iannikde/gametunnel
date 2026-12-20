// Vorschau im Browser: spielt die Befehle der App mit Beispieldaten nach.
// Nur für `pnpm dev` ohne Tauri, nie im fertigen Programm.
import type { Platform } from "../requests/client";
import type { AppInfo } from "../requests/generated/AppInfo";
import type { FriendStatus } from "../requests/generated/FriendStatus";
import type { GameProfile } from "../requests/generated/GameProfile";
import type { HostStatus } from "../requests/generated/HostStatus";
import type { UpdateInfo } from "../requests/generated/UpdateInfo";

const OWN_ID = "4f45862b5bb41ec2c6fd4a67404f1bcd35c5df5cba6da840a88b517b74d76771";
const OTHER_ID = "d0c129aa082a9d91f58f0505872a9869df10f86ef3cc771c3755012c8c094946";
const THIRD_ID = "9a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f9";

const profiles: GameProfile[] = [
  {
    id: "satisfactory",
    name: "Satisfactory",
    ports: [
      { protocol: "udp", port: 7777 },
      { protocol: "tcp", port: 7777 },
      { protocol: "tcp", port: 8888 },
    ],
    hint: "Server-Manager → Server hinzufügen. Nicht über „Spiel beitreten“.",
  },
  {
    id: "minecraft",
    name: "Minecraft Java",
    ports: [{ protocol: "tcp", port: 25565 }],
    hint: "Mehrspieler → Server hinzufügen → Serveradresse.",
  },
  {
    id: "valheim",
    name: "Valheim",
    ports: [
      { protocol: "udp", port: 2456 },
      { protocol: "udp", port: 2457 },
    ],
    hint: "Spiel starten → Server beitreten → Server hinzufügen.",
  },
  { id: "factorio", name: "Factorio", ports: [{ protocol: "udp", port: 34197 }], hint: "Mehrspieler → Über Adresse verbinden." },
  { id: "terraria", name: "Terraria", ports: [{ protocol: "tcp", port: 7777 }], hint: "" },
  {
    id: "zomboid",
    name: "Project Zomboid",
    ports: [
      { protocol: "udp", port: 16261 },
      { protocol: "udp", port: 16262 },
    ],
    hint: "",
  },
];

export function fakePlatform(): Platform {
  const listeners = new Map<string, Set<(payload: unknown) => void>>();
  const emit = (event: string, payload: unknown) => listeners.get(event)?.forEach((handler) => handler(payload));

  const host: HostStatus = {
    host_id: OWN_ID,
    enabled: true,
    name: "Alex",
    has_password: true,
    target_ip: "192.168.178.141",
    target_ip_fixed: false,
    servers: [
      { id: "s1", name: "Satisfactory", profile_id: "satisfactory", hint: profiles[0]!.hint, ports: profiles[0]!.ports, status: "online" },
      { id: "s2", name: "Valheim", profile_id: "valheim", hint: profiles[2]!.hint, ports: profiles[2]!.ports, status: "unknown" },
    ],
    friends: [
      { id: OTHER_ID, name: "Max", online: true, path: { kind: "direct", remote: "[2a02::1]:50665", rtt_ms: 18 } },
      { id: THIRD_ID, name: "Lena", online: false, path: null },
    ],
  };

  const friend: FriendStatus = {
    name: "Alex",
    hosts: [
      {
        id: OTHER_ID,
        name: "Max",
        state: { kind: "online" },
        loopback: "127.0.0.2",
        loopback_fallback: false,
        path: { kind: "relay", remote: "https://euc1-1.relay.n0.iroh.link./", rtt_ms: 51 },
        servers: profiles.map((profile) => ({
          id: profile.id,
          name: profile.name,
          profile_id: profile.id,
          hint: profile.hint,
          status: profile.ports.some((port) => port.protocol === "tcp") ? "online" : "unknown",
          address: `127.0.0.2:${profile.ports[0]!.port}`,
          ports: profile.ports,
          conflicts: [],
        })),
      },
      {
        id: THIRD_ID,
        name: "Lena",
        state: { kind: "needs_password", reason: "Passwort falsch" },
        loopback: "127.0.0.3",
        loopback_fallback: false,
        path: null,
        servers: [],
      },
    ],
  };

  const info: AppInfo = { version: "0.2.0", id: OWN_ID, invite_link: `gametunnel://join/${OWN_ID}`, start_error: null };
  // Erst bei der nächsten Suche ein Beispiel zeigen. Die Vorschau lädt nichts herunter.
  const update: UpdateInfo = { version: "1.0.0", major: true, notes: "Beispiel für eine neue Hauptversion in der Vorschau." };
  let firstCheck = true;
  const invalid = (message: string) => Promise.reject({ kind: "invalid", message });
  const changed = () => {
    emit("host-status", structuredClone(host));
    emit("friend-status", structuredClone(friend));
  };

  const commands: Record<string, (args: Record<string, unknown>) => unknown> = {
    app_info: () => info,
    updates_enabled: () => true,
    check_update: () => {
      const available = !firstCheck && info.version !== update.version;
      firstCheck = false;
      return available ? update : null;
    },
    install_update: async ({ version, confirmMajor, confirmConnections }) => {
      const active = host.enabled || friend.hosts.some((h) => h.state.kind === "online");
      if (version !== update.version || confirmMajor !== true || (active && confirmConnections !== true))
        return invalid("Bestätigung fehlt.");
      for (const percent of [0, 25, 50, 75, 100]) {
        emit("update-progress", percent);
        await new Promise((resolve) => setTimeout(resolve, 400));
      }
      info.version = update.version;
      return null;
    },
    profiles: () => profiles,
    host_status: () => structuredClone(host),
    friend_status: () => structuredClone(friend),
    factorio_available: () => false,
    take_invite: () => null,
    host_detect_servers: () => (host.servers.some((s) => s.profile_id === "minecraft") ? [] : ["minecraft"]),
    copy_text: () => null,
    copy_invite: () => null,
    open_config_dir: () => null,
    set_name: ({ name }) => {
      host.name = String(name);
      friend.name = String(name);
      changed();
      return null;
    },
    host_set_enabled: ({ enabled }) => {
      host.enabled = Boolean(enabled);
      changed();
      return null;
    },
    host_set_password: ({ password }) => {
      if (!String(password).trim()) return invalid("Passwort ist leer");
      host.has_password = true;
      changed();
      return null;
    },
    host_set_target_ip: ({ ip }) => {
      host.target_ip_fixed = ip !== null;
      host.target_ip = (ip as string | null) ?? "192.168.178.141";
      changed();
      return null;
    },
    host_add_server: ({ profileId, name }) => {
      const profile = profiles.find((p) => p.id === profileId);
      if (!profile) return invalid("Eigene Ports gibt es in der Vorschau nicht");
      host.servers.push({
        id: `s${host.servers.length + 10}`,
        name: (name as string | undefined) ?? profile.name,
        profile_id: profile.id,
        hint: profile.hint,
        ports: profile.ports,
        status: "offline",
      });
      changed();
      return null;
    },
    host_remove_server: ({ id }) => {
      host.servers = host.servers.filter((s) => s.id !== id);
      changed();
      return null;
    },
    host_remove_friend: ({ id }) => {
      host.friends = host.friends.filter((f) => f.id !== id);
      changed();
      return null;
    },
    friend_add_host: ({ text, password }) => {
      const id = String(text).match(/[0-9a-f]{64}/)?.[0];
      if (!id) return invalid("Keine gültige ID gefunden. Füge die ID oder den Einladungslink des Hosts ein.");
      const known = friend.hosts.find((h) => h.id === id);
      if (known) known.state = password === "richtig" ? { kind: "online" } : { kind: "needs_password", reason: "Passwort falsch" };
      changed();
      return id;
    },
    friend_remove_host: ({ id }) => {
      friend.hosts = friend.hosts.filter((h) => h.id !== id);
      changed();
      return null;
    },
  };

  return {
    invoke: async (command, args = {}) => {
      const run = commands[command];
      if (!run) throw `Befehl ${command} fehlt in der Vorschau`;
      return run(args);
    },
    listen: async (event, handler) => {
      const set = listeners.get(event) ?? new Set();
      set.add(handler);
      listeners.set(event, set);
      return () => set.delete(handler);
    },
  };
}
