// Vorschau im Browser: spielt die Befehle der App mit Beispieldaten nach.
// Nur für `pnpm dev` ohne Tauri, nie im fertigen Programm.
import type { Platform } from "../requests/client";
import type { ChatView } from "../requests/chat";
import type { CouchOptions, DriverResult, SplitLayout, StreamFps, StreamResolution, StreamSettings } from "../requests/couch";
import type { AppInfo } from "../requests/generated/AppInfo";
import type { FriendStatus } from "../requests/generated/FriendStatus";
import type { GameProfile } from "../requests/generated/GameProfile";
import type { HostStatus } from "../requests/generated/HostStatus";
import type { HttpsStatus } from "../requests/generated/HttpsStatus";
import type { UpdateCheck, UpdateInfo } from "../requests/update";
import { completeRegions, splitGuestsReady } from "../store/split-layout";
import { splitPreview } from "./split-preview";

const OWN_ID = "4f45862b5bb41ec2c6fd4a67404f1bcd35c5df5cba6da840a88b517b74d76771";
const OTHER_ID = "d0c129aa082a9d91f58f0505872a9869df10f86ef3cc771c3755012c8c094946";
const FOURTH_ID = "c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2";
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
    web_games: [],
    servers: [
      { id: "s1", name: "Satisfactory", profile_id: "satisfactory", hint: profiles[0]!.hint, ports: profiles[0]!.ports, status: "online" },
      { id: "s2", name: "Valheim", profile_id: "valheim", hint: profiles[2]!.hint, ports: profiles[2]!.ports, status: "unknown" },
    ],
    friends: [
      {
        id: OTHER_ID,
        name: "Max",
        app_version: "0.3.1-experimental.5",
        online: true,
        web_supported: true,
        path: { kind: "direct", remote: "[2a02::1]:50665", rtt_ms: 18 },
      },
      { id: THIRD_ID, name: "Lena", app_version: null, online: false, web_supported: false, path: null },
      { id: "guest-2", name: "Mia", app_version: null, online: true, web_supported: true, path: null },
      { id: "guest-3", name: "Sam", app_version: "0.3.0", online: true, web_supported: true, path: null },
      { id: "guest-4", name: "Kim", app_version: "0.3.1-experimental.1", online: true, web_supported: true, path: null },
    ],
  };

  const friend: FriendStatus = {
    name: "Alex",
    hosts: [
      {
        id: OTHER_ID,
        name: "Max",
        app_version: "0.3.1-experimental.5",
        state: { kind: "online" },
        loopback: "127.0.0.2",
        loopback_fallback: false,
        web_invites: [],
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
        app_version: null,
        state: { kind: "needs_password", reason: "Passwort falsch" },
        loopback: "127.0.0.3",
        loopback_fallback: false,
        web_invites: [],
        path: null,
        servers: [],
      },
      // Hat eingeladen, ist online und hostet gerade nicht.
      {
        id: FOURTH_ID,
        name: "Nina",
        app_version: "0.3.1-experimental.5",
        state: { kind: "present" },
        loopback: "127.0.0.4",
        loopback_fallback: false,
        web_invites: [],
        path: { kind: "direct", remote: "[2a02::2]:50665", rtt_ms: 22 },
        servers: [],
      },
    ],
  };

  const info: AppInfo = { version: "0.3.0", id: OWN_ID, invite_link: `gametunnel://join/${OWN_ID}`, start_error: null };
  // Das Beispielangebot erscheint erst nach Aktivierung. Die Vorschau lädt nichts herunter.
  const update: UpdateInfo = {
    version: "0.3.1-experimental.5",
    experimental: true,
    major: false,
    notes: "Wähle bis zu 60 FPS, pausiere den Stream und teste die Qualität über das Relay. Gäste sehen mit F8 die Statistik.",
  };
  let experimental = false;
  let showPeerVersions = false;
  let relay: string | null = null;
  let pongEnabled = false;
  let quality: StreamSettings = { resolution: "p1080", fps: "30" };
  const testId = crypto.randomUUID();
  let selfId: string | null = null;
  let localHttps: HttpsStatus = "missing";
  // ?driver=missing zeigt im Browser die Einrichtung ohne einen echten Download.
  let driver = new URLSearchParams(globalThis.location?.search).get("driver") ?? "ready";
  let inviteNumber = 0;
  const invalid = (message: string) => Promise.reject({ kind: "invalid", message });
  const conversations = new Map<string, ChatView["messages"]>([
    [
      OTHER_ID,
      [
        { id: "1", mine: false, text: "Noch eine Runde?", timestamp: Date.now() - 150_000 },
        { id: "2", mine: true, text: "Bin dabei! Schickst du mir die Einladung?", timestamp: Date.now() - 85_000 },
      ],
    ],
    [THIRD_ID, [{ id: "3", mine: false, text: "Ich bin morgen wieder online.", timestamp: Date.now() - 86_400_000 }]],
  ]);
  function conversation(id: string): ChatView {
    const online = host.friends.find((peer) => peer.id === id)?.online;
    const joined = ["online", "present"].includes(friend.hosts.find((peer) => peer.id === id)?.state.kind ?? "");
    return {
      status: online ? "direct" : joined ? "relay" : "offline",
      messages: conversations.get(id) ?? [],
    };
  }
  function saveMessages(id: string, messages: ChatView["messages"]) {
    conversations.set(id, messages.slice(-200));
    emit("chat-changed", { id, incoming: false });
    return conversation(id);
  }
  const changed = () => {
    emit("host-status", structuredClone(host));
    emit("friend-status", structuredClone(friend));
  };

  const commands: Record<string, (args: Record<string, unknown>) => unknown> = {
    app_info: () => info,
    relay_status: () => ({ url: relay, connected: !!relay }),
    relay_connect: ({ url }) => {
      relay = new URL(String(url).includes("://") ? String(url) : "https://" + String(url)).href;
      return { url: relay, connected: true };
    },
    relay_disconnect: () => {
      relay = null;
      return { url: null, connected: false };
    },
    show_peer_versions: () => showPeerVersions,
    set_show_peer_versions: ({ enabled }) => {
      showPeerVersions = enabled === true;
      return null;
    },
    self_invite_id: () => selfId,
    set_self_invite_enabled: ({ enabled }) => {
      selfId = enabled === true ? testId : null;
      return selfId;
    },
    pong_enabled: () => pongEnabled,
    set_pong_enabled: ({ enabled }) => {
      pongEnabled = enabled === true;
      return null;
    },
    updates_enabled: () => true,
    experimental_updates: () => experimental,
    set_experimental_updates: ({ enabled }) => {
      experimental = enabled === true;
      return null;
    },
    check_update: (): UpdateCheck => ({
      stable: "0.3.0",
      experimental_unavailable: false,
      available: experimental && info.version !== update.version ? update : null,
    }),
    install_update: async ({ version, confirmExperimental, confirmConnections }) => {
      const active = host.enabled || friend.hosts.some((h) => h.state.kind === "online");
      if (!experimental || version !== update.version || confirmExperimental !== true || (active && confirmConnections !== true))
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
    chat_status: ({ id }) => conversation(String(id)),
    chat_send: ({ id, text }) => {
      const current = conversation(String(id));
      if (current.status !== "direct") return invalid("Keine direkte Verbindung.");
      return saveMessages(String(id), [
        ...current.messages,
        { id: crypto.randomUUID(), text: String(text), mine: true, timestamp: Date.now() },
      ]);
    },
    chat_delete: ({ id, messageId }) =>
      saveMessages(
        String(id),
        conversation(String(id)).messages.filter((message) => message.id !== messageId),
      ),
    chat_clear: ({ id }) => saveMessages(String(id), []),
    couch_options: (): CouchOptions => ({
      supported: true,
      driver: driver === "ready",
      restart_required: driver === "restart",
      minimized: driver === "ready" ? ["1"] : [],
      windows:
        driver === "ready"
          ? [
              ["1", "LEGO Marvel Super Heroes"],
              ["2", "C-Dogs SDL"],
              ["3", "Abendrennen · 2 Spieler"],
              ["4", "Abendrennen · 4 Spieler"],
            ]
          : [],
    }),
    couch_install_driver: async (): Promise<DriverResult> => {
      await new Promise((resolve) => setTimeout(resolve, 1200));
      if (driver === "error") return invalid("Download fehlgeschlagen. Prüfe deine Internetverbindung und versuche es erneut.");
      if (driver === "ready") return "ready";
      driver = "restart";
      return "restart";
    },
    couch_driver: () => null,
    couch_preview: ({ windowId }) =>
      windowId === "1"
        ? invalid("Das Spiel ist minimiert. Öffne es im Fenstermodus und starte die Vorschau erneut.")
        : splitPreview(windowId === "4" ? 4 : 2),
    couch_split: ({ layout, resolution, fps = "30" }) => {
      if (host.web_games.some((game) => game.couch)) return invalid("Beende zuerst die laufende Couch-Koop-Runde.");
      const { guests, full_guests, regions, width, height } = layout as SplitLayout;
      if (!splitGuestsReady(host, guests, selfId)) return invalid("Ein Gast ist nicht mehr erreichbar.");
      if (!completeRegions({ width, height }, { guests, fullGuests: full_guests ?? [] }, regions))
        return invalid("Prüfe die Ausschnitte deiner Gäste.");
      host.web_games.push({
        id: crypto.randomUUID(),
        name: "Couch-Koop · Split-Screen",
        couch: "split",
        port: 0,
        split_guests: guests,
        ...(full_guests && { full_guests }),
        resolution: resolution as StreamResolution,
        fps: fps as StreamFps,
      });
      changed();
      return null;
    },
    couch_start: ({ windowId, resolution, fps = "30" }) => {
      if (host.web_games.some((game) => game.couch)) return invalid("Beende zuerst die laufende Couch-Koop-Runde.");
      const pong = windowId === null;
      if (pong && !pongEnabled) return invalid("Pong ist deaktiviert.");
      host.web_games.push({
        id: crypto.randomUUID(),
        name: pong ? "Couch-Koop · Doppel-Pong" : "Couch-Koop · Spielfenster",
        couch: pong ? "pong" : "window",
        ...(!pong && { resolution: resolution as StreamResolution }),
        fps: fps as StreamFps,
        port: 0,
      });
      changed();
      return null;
    },
    stream_settings: () => ({ ...quality }),
    couch_quality: ({ gameId, resolution, fps }) => {
      const game = host.web_games.find((item) => item.id === gameId);
      if (gameId !== null && !game?.couch) return invalid("Die Runde ist beendet.");
      quality = { resolution: game?.couch === "pong" ? quality.resolution : (resolution as StreamResolution), fps: fps as StreamFps };
      if (game) {
        if (game.couch !== "pong") game.resolution = quality.resolution;
        game.fps = quality.fps;
        changed();
      }
      return null;
    },
    couch_pause: ({ gameId, paused }) => {
      const game = host.web_games.find((item) => item.id === gameId);
      if (!game?.couch) return invalid("Die Runde ist beendet.");
      game.paused = !!paused;
      changed();
      return null;
    },
    couch_status: () => "Spiel läuft.",
    host_detect_servers: () => (host.servers.some((s) => s.profile_id === "minecraft") ? [] : ["minecraft"]),
    web_detect: () => [5173, 3000],
    web_share: ({ name, address }) => {
      const port = Number(String(address).match(/^(?:http:\/\/)?(?:(?:localhost|127\.0\.0\.1|\[::1\]):)?(\d{1,5})\/?$/)?.[1]);
      if (!port || port > 65535) return invalid("Bitte eine lokale Spieladresse mit gültigem Port angeben.");
      if (host.web_games.some((game) => game.port === port)) return invalid("Das Spiel wurde bereits hinzugefügt.");
      host.web_games.push({ id: String(port), name: String(name), port });
      changed();
      return null;
    },
    web_stop: ({ gameId }) => {
      host.web_games = host.web_games.filter((game) => game.id !== gameId);
      for (const contact of friend.hosts) contact.web_invites = contact.web_invites.filter((game) => !game.id.startsWith(`${gameId}-`));
      changed();
      return null;
    },
    // Zum Ausprobieren beide Rollen im selben Vorschaufenster zeigen.
    web_invite: ({ friendId, gameId }) => {
      const peer = host.friends.find((f) => f.id === friendId);
      const game = host.web_games.find((g) => g.id === gameId);
      if (!peer?.online || !peer.web_supported || !game || !host.enabled) return invalid("Spiel oder Freund gerade nicht erreichbar.");
      const slot = game.split_guests?.indexOf(peer.id) ?? -1;
      if (game.couch === "split" && slot < 0) return invalid("Kein Platz zugewiesen.");
      if (
        game.couch &&
        game.couch !== "split" &&
        friend.hosts.some((h) => h.id !== peer.id && h.web_invites.some((g) => g.id.startsWith(`${game.id}-`)))
      )
        return invalid("Du hast für diese Runde bereits einen anderen Gast eingeladen.");
      let contact = friend.hosts.find((h) => h.id === peer.id);
      if (!contact) {
        contact = {
          id: peer.id,
          name: peer.name,
          app_version: peer.app_version,
          state: { kind: "online" },
          loopback: `127.0.0.${friend.hosts.length + 2}`,
          loopback_fallback: false,
          path: peer.path,
          web_invites: [],
          servers: [],
        };
        friend.hosts.push(contact);
      }
      const name = game.couch === "split" ? `Split-Screen · Spieler ${slot + 2}` : game.name;
      contact.web_invites = [
        ...contact.web_invites.filter((g) => !g.id.startsWith(`${game.id}-`)),
        { id: `${game.id}-${++inviteNumber}`, name },
      ];
      changed();
      return null;
    },
    web_https_status: () => localHttps,
    web_https_install: () => {
      localHttps = "ready";
      return null;
    },
    web_https_remove: () => {
      localHttps = "missing";
      return null;
    },
    web_open: ({ hostId, inviteId }) =>
      friend.hosts.some((h) => h.id === hostId && h.state.kind === "online" && h.web_invites.some((g) => g.id === inviteId))
        ? null
        : invalid("Die Einladung ist abgelaufen."),
    web_open_self: ({ gameId, friendId }) => {
      const game = host.web_games.find((item) => item.id === gameId);
      if (!selfId || friendId !== selfId || !game?.couch || (game.couch === "split" && !game.split_guests?.includes(selfId)))
        return invalid("Die Testeinladung ist abgelaufen.");
      return null;
    },
    web_open_local: ({ gameId }) => {
      const game = host.web_games.find((game) => game.id === gameId);
      if (!game) return invalid("Die Runde ist beendet.");
      if (game.couch && game.couch !== "pong") return invalid("Nur Gäste können das Spielfenster im Browser öffnen.");
      return null;
    },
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
      if (!host.enabled) for (const contact of friend.hosts) contact.web_invites = [];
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
      const contact = friend.hosts.find((h) => h.id === id);
      if (contact) contact.web_invites = [];
      changed();
      return null;
    },
    friend_add_host: ({ text, password }) => {
      const id = String(text).match(/[0-9a-f]{64}/)?.[0];
      if (!id) return invalid("Keine gültige ID gefunden. Füge die ID oder den Einladungslink des Hosts ein.");
      const known = friend.hosts.find((h) => h.id === id);
      if (known) {
        known.state = password === "richtig" ? { kind: "online" } : { kind: "needs_password", reason: "Passwort falsch" };
        known.app_version = known.state.kind === "online" ? "0.3.0" : null;
      }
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
