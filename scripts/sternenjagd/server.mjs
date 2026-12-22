// Startet Sternenjagd auf diesem PC. GameTunnel stellt den HTTPS-Zugang bereit.
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { extname } from "node:path";
import { pathToFileURL } from "node:url";
import { WebSocket, WebSocketServer } from "ws";
import { createArena } from "./arena.mjs";

const HOST = "127.0.0.1";
const TUNNEL = /^spiel-[0-9a-f]{32}\.gt-[0-9a-f]{32}\.localhost:([1-9]\d{0,4})$/;
const FILES = new Set(["/index.html", "/style.css", "/game.js", "/art.js", "/network.js"]);
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
};

// Bei GameTunnel stammt der Port vom lokalen HTTPS-Zugang des jeweiligen Spielers.
function allowedOrigin(request, requireOrigin = false) {
  const { host, origin } = request.headersDistinct;
  if (host?.length !== 1) return null;
  const name = host[0];
  const port = request.socket.localPort;
  const local = name === `${HOST}:${port}` || name === `localhost:${port}` || (port === 80 && [HOST, "localhost"].includes(name));
  const tunnel = TUNNEL.exec(name);
  if (!local && (!tunnel || Number(tunnel[1]) > 65535)) return null;
  const expected = `${local ? "http" : "https"}://${name}`;
  if ((requireOrigin || origin) && (origin?.length !== 1 || origin[0] !== expected)) return null;
  return expected;
}

async function serveFile(request, response) {
  const origin = allowedOrigin(request);
  if (!origin) return response.writeHead(403).end();
  if (!["GET", "HEAD"].includes(request.method)) return response.writeHead(405, { Allow: "GET, HEAD" }).end();

  const path = request.url.split("?")[0];
  const file = path === "/" ? "/index.html" : path;
  if (!FILES.has(file)) return response.writeHead(404).end();
  try {
    const data = await readFile(new URL(`./public${file}`, import.meta.url));
    response.writeHead(200, {
      "Content-Type": TYPES[extname(file)],
      "Content-Length": data.length,
      "Cache-Control": "no-store",
      "X-Content-Type-Options": "nosniff",
      "Cross-Origin-Resource-Policy": "same-origin",
      "Content-Security-Policy": [
        "default-src 'self'",
        "img-src 'self' data:",
        "frame-ancestors 'none'",
        "base-uri 'none'",
        "object-src 'none'",
        `connect-src ${origin.replace("http", "ws")}`,
      ].join("; "),
    });
    response.end(request.method === "HEAD" ? undefined : data);
  } catch {
    response.writeHead(404).end();
  }
}

function parseMessage(data) {
  try {
    const message = JSON.parse(data.toString());
    if (message?.type === "rematch") return message;
    if (message?.type === "ping" && Number.isFinite(message.t)) return message;
    if (message?.type === "input" && [-1, 0, 1].includes(message.x) && [-1, 0, 1].includes(message.y) && typeof message.boost === "boolean")
      return message;
  } catch {
    // Auch ungültiger Text beendet nur die betroffene Verbindung.
  }
  return null;
}

function attachPlayer(socket, arena, slot) {
  let messages = 0;
  let lastInput = 0;
  let lastPong = performance.now();
  socket.on("pong", () => {
    lastPong = performance.now();
  });
  socket.on("message", (data, binary) => {
    if (socket.readyState !== WebSocket.OPEN) return;
    if (binary || ++messages > 150) return socket.terminate();
    const message = parseMessage(data);
    if (!message) return socket.close(1008, "Ungültige Eingabe");
    if (message.type === "ping") return socket.send(JSON.stringify({ type: "pong", t: message.t }));
    if (message.type === "rematch") return arena.rematch(slot);
    lastInput = performance.now();
    const { x, y, boost } = message;
    arena.input(slot, { x, y, boost });
  });

  const watchdog = setInterval(() => {
    messages = 0;
    if (socket.readyState !== WebSocket.OPEN) return;
    const now = performance.now();
    if (now - lastPong > 15_000) return socket.terminate();
    if (now - lastPong > 5_000) socket.ping();
    if (lastInput && now - lastInput > 1_000) {
      arena.input(slot, { x: 0, y: 0, boost: false });
      lastInput = 0;
    }
  }, 1_000);
  socket.once("close", () => clearInterval(watchdog));
}

export function createGameServer() {
  const server = createServer({ headersTimeout: 5_000, requestTimeout: 10_000 }, serveFile);
  const ws = new WebSocketServer({ noServer: true, clientTracking: false, perMessageDeflate: false, maxPayload: 256, closeTimeout: 1_000 });
  const arena = createArena();
  const sockets = [null, null];

  function broadcast() {
    const state = JSON.stringify({ type: "state", ...arena.snapshot() });
    for (const socket of sockets) {
      if (socket?.readyState !== WebSocket.OPEN) continue;
      if (socket.bufferedAmount > 64 * 1024) socket.terminate();
      else socket.send(state);
    }
  }

  function join(socket) {
    socket.on("error", () => socket.terminate());
    const slot = sockets.indexOf(null);
    if (slot === -1) {
      socket.send(JSON.stringify({ type: "full" }));
      return socket.close(1000, "Beide Plätze belegt");
    }
    sockets[slot] = socket;
    arena.join(slot);
    attachPlayer(socket, arena, slot);
    socket.once("close", () => {
      sockets[slot] = null;
      arena.leave(slot);
      broadcast();
    });
    socket.send(JSON.stringify({ type: "hello", slot }));
    broadcast();
  }

  server.on("upgrade", (request, socket, head) => {
    if (request.url !== "/play" || !allowedOrigin(request, true)) {
      socket.on("error", () => socket.destroy());
      socket.end("HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n");
      return;
    }
    ws.handleUpgrade(request, socket, head, join);
  });

  // Feste Simulationsschritte, gemeinsame Momentaufnahme nach jedem zweiten Schritt.
  const step = 1000 / 60;
  let previous = performance.now();
  let ticks = 0;
  const clock = setInterval(() => {
    const now = performance.now();
    previous = Math.max(previous, now - 100);
    while (now - previous >= step) {
      previous += step;
      if (!sockets.some(Boolean)) continue;
      arena.tick(1 / 60);
      if (++ticks % 2 === 0) broadcast();
    }
  }, step).unref();
  server.once("close", () => clearInterval(clock));
  return server;
}

function start() {
  const port = Number(process.env.PORT ?? 5173);
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    console.error("Bitte für PORT eine Zahl von 1 bis 65535 angeben.");
    process.exitCode = 1;
    return;
  }
  const server = createGameServer();
  server.on("error", (error) => {
    console.error(
      error.code === "EADDRINUSE"
        ? `Port ${port} ist bereits belegt. Beende den anderen Server oder wähle mit PORT einen freien Port.`
        : "Sternenjagd konnte auf diesem PC nicht gestartet werden.",
    );
    process.exitCode = 1;
  });
  server.listen(port, HOST, () => {
    console.log(`Sternenjagd läuft auf http://${HOST}:${port}/`);
    console.log("GameTunnel → Hosten → Browser-Spiel hinzufügen. Füge die Adresse oben ein.");
    console.log("Öffne das Spiel einmal und lade deinen Freund über die drei Punkte ein.");
    console.log("Fliegen mit WASD oder Pfeiltasten, Schub mit der Leertaste. Zum Beenden hier Strg+C drücken.");
  });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) start();
