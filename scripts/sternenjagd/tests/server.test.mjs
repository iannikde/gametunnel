// Prüft den Spielserver mit echten HTTP- und WebSocket-Verbindungen auf diesem PC.
import assert from "node:assert/strict";
import { on, once } from "node:events";
import { request } from "node:http";
import test from "node:test";
import { WebSocket } from "ws";
import { createGameServer } from "../server.mjs";

const TUNNEL = `spiel-${"a".repeat(32)}.gt-${"f".repeat(32)}.localhost:55555`;

async function setup(t) {
  const server = createGameServer().listen(0, "127.0.0.1");
  await once(server, "listening");
  const { port } = server.address();
  const local = `127.0.0.1:${port}`;
  t.after(() => server.close());

  function http(path, host = local, method = "GET") {
    return new Promise((resolve, reject) => {
      request({ host: "127.0.0.1", port, path, method, headers: { Host: host } }, (response) => {
        response.resume();
        resolve(response);
      })
        .on("error", reject)
        .end();
    });
  }

  function connect(host = local, origin = `http://${host}`) {
    const socket = new WebSocket(`ws://${local}/play`, { headers: { Host: host }, origin });
    t.after(() => socket.terminate());
    return socket;
  }

  function player(...args) {
    const socket = connect(...args);
    const messages = on(socket, "message", { close: ["close"], signal: t.signal });
    async function receive(match = () => true) {
      for (;;) {
        const { value, done } = await messages.next();
        assert.ok(!done, "Verbindung vor der erwarteten Nachricht geschlossen");
        const message = JSON.parse(value[0].toString());
        if (match(message)) return message;
      }
    }
    return { socket, receive };
  }

  return { port, local, http, connect, player };
}

test("Liefert nur die Spieldateien an lokale Browser und GameTunnel aus", async (t) => {
  const { port, local, http } = await setup(t);
  const page = await http("/", TUNNEL);
  assert.equal(page.statusCode, 200);
  assert.ok(page.headers["content-security-policy"].includes(`connect-src wss://${TUNNEL}`));
  assert.equal(page.headers["access-control-allow-origin"], undefined);
  assert.equal((await http("/", `localhost:${port}`, "HEAD")).statusCode, 200);
  for (const file of ["/style.css", "/game.js", "/art.js", "/network.js"]) {
    assert.equal((await http(file, TUNNEL)).statusCode, 200);
  }
  assert.equal((await http("/", local, "POST")).statusCode, 405);
  assert.equal((await http("/server.mjs")).statusCode, 404);
  assert.equal((await http("/assets/../index.html")).statusCode, 404);
  for (const host of ["fremd.example", "spiel.localhost:5173", TUNNEL.replace("55555", "65536"), TUNNEL + ".example"]) {
    assert.equal((await http("/", host)).statusCode, 403);
  }
});

test("Verlangt den zum Host passenden WebSocket-Ursprung", { timeout: 5000 }, async (t) => {
  const { local, connect } = await setup(t);
  for (const [host, origin] of [
    [TUNNEL, `http://${TUNNEL}`],
    [local, `https://${TUNNEL}`],
    [local, ""],
  ]) {
    const [error] = await once(connect(host, origin), "error");
    assert.match(error.message, /403/);
  }
});

test("Teilt den Spielstand, begrenzt auf zwei Personen und gibt Plätze wieder frei", { timeout: 5000 }, async (t) => {
  const { player } = await setup(t);
  const host = player();
  assert.deepEqual(await host.receive(), { type: "hello", slot: 0 });
  const warmup = await host.receive();
  assert.equal(warmup.phase, "warmup");
  assert.equal(host.socket.extensions, "");
  host.socket.send(JSON.stringify({ type: "input", x: 1, y: 0, boost: false }));
  await host.receive((state) => state.players[0].x > warmup.players[0].x);

  const guest = player(TUNNEL, `https://${TUNNEL}`);
  assert.deepEqual(await guest.receive(), { type: "hello", slot: 1 });
  const countdown = await host.receive((state) => state.phase === "countdown");
  assert.deepEqual(await guest.receive(), countdown);
  guest.socket.send(JSON.stringify({ type: "ping", t: 12.5 }));
  assert.deepEqual(await guest.receive((message) => message.type === "pong"), { type: "pong", t: 12.5 });

  const third = player();
  const closed = once(third.socket, "close");
  assert.deepEqual(await third.receive(), { type: "full" });
  await closed;
  host.socket.close();
  const alone = await guest.receive((state) => state.phase === "warmup");
  assert.equal(alone.players[0], null);
  assert.deepEqual(await player().receive(), { type: "hello", slot: 0 });
});

test("Ungültige Eingaben beenden nur die betroffene Verbindung", { timeout: 5000 }, async (t) => {
  const { player } = await setup(t);
  const first = player();
  const second = player();
  await second.receive();
  await first.receive((state) => state.phase === "countdown");
  second.socket.send(JSON.stringify({ type: "input", x: 2, y: 0, boost: false }));
  const [code] = await once(second.socket, "close");
  assert.equal(code, 1008);
  await first.receive((state) => state.phase === "warmup");
});
