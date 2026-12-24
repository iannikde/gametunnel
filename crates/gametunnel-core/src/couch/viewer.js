// Das Spiel bleibt auf dem Host. Der Browser erhält sein Bild und optional den Spielton.
const get = (id) => document.getElementById(id);
const picture = get("picture");
const ctx = picture.getContext("2d", { alpha: false });
const pad = get("pad");
const expand = get("expand");
const held = new Set();
const buttons = new Map([
  ["ArrowUp", 1],
  ["ArrowDown", 2],
  ["ArrowLeft", 4],
  ["ArrowRight", 8],
  ["Enter", 16],
  ["Backspace", 32],
  ["KeyQ", 256],
  ["KeyE", 512],
  ["KeyJ", 4096],
  ["KeyK", 8192],
  ["KeyU", 16384],
  ["KeyI", 32768],
]);
// Belegung der Gamepad API auf XInput. LT und RT sind analog, die Systemtaste entfällt.
const standard = [4096, 8192, 16384, 32768, 256, 512, 0, 0, 32, 16, 64, 128, 1, 2, 4, 8];
let lastInput;
let lastSent = 0;
let socket;
let local = false;
let pong = false;
let joined = false;
let enabled = false;
let lastFrame = 0;
let lastDrawn = 0;
let sequence = 0;
let full = false;
const metrics = location.hash === "#relay-test" ? relayMetrics() : null;

// Das Fragment schaltet nur die Anzeige ein. Die Gastrolle kommt vom Host.
// Alle empfangenen Bilddaten zählen, bei FPS nur tatsächlich gezeichnete Bilder.
function relayMetrics() {
  const label = get("metrics");
  const rate = new Intl.NumberFormat("de-DE", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
  let start;
  let frames = 0;
  let bytes = 0;
  return {
    received(size) {
      if (local || document.hidden) return;
      start ??= performance.now();
      bytes += size;
    },
    drawn() {
      if (start !== undefined) frames++;
    },
    update() {
      if (start === undefined || document.hidden) return;
      const now = performance.now();
      const elapsed = now - start;
      if (elapsed < 1000) return;
      const fps = Math.round(frames * 1000 / elapsed);
      const mbps = rate.format(bytes * 8 / (elapsed * 1000));
      label.textContent = `Relay-Test · ${fps} FPS · ${mbps} Mbit/s`;
      label.hidden = false;
      start = now;
      frames = bytes = 0;
    },
    reset() {
      label.hidden = true;
      start = undefined;
      frames = bytes = 0;
    },
  };
}

function panel(message, retry = false) {
  get("panel").hidden = !message;
  get("message").textContent = message;
  get("retry").hidden = !retry;
}

function controls() {
  get("left").textContent = local ? "Links · Du" : "Links";
  get("right").textContent = local ? "Rechts" : "Rechts · Du";
  get("connection").textContent = !pong ? "Verbunden" : joined ? "Zu zweit" : local ? "Lokal" : "Warte auf Host";
  if (pong) {
    get("controls").textContent = !local
      ? "Du spielst rechts. Bewege dich mit ↑ und ↓ oder dem linken Stick."
      : joined
        ? "Du spielst links mit W und S. Haltet den Ball gemeinsam im Spiel."
        : "Links mit W und S, rechts mit ↑ und ↓. Dein Gast übernimmt nach der Einladung die rechte Seite.";
  } else {
    get("controls").textContent =
      "Mit Gamepad kannst du beide Sticks nutzen. Lass zum Start alle Tasten und Sticks los. WASD steuert den linken Stick, Pfeile das Steuerkreuz. Enter für Start, J K U I für A B X Y.";
  }
}

function setEnabled(value) {
  enabled = value;
  pad.setAttribute("aria-pressed", String(value));
  pad.textContent = value ? "Controller pausieren" : "Controller aktivieren";
  expand.title = !pad.hidden && !value ? "Vollbild mit Controller" : "Vollbild";
  expand.setAttribute("aria-label", expand.title);
  held.clear();
  transmit();
}

function axis(value) {
  const clamped = Math.max(-1, Math.min(1, value || 0));
  return Math.round(clamped * (clamped < 0 ? 32768 : 32767));
}

function trigger(button) {
  return Math.round(255 * Math.max(0, Math.min(1, button?.value ?? 0)));
}

function readInput(sample, gamepad) {
  const pressed = (code) => Number(held.has(code));
  let mask = 0;
  for (const [key, bit] of buttons) {
    if (local && pong && key.startsWith("Arrow")) continue;
    if (held.has(key)) mask |= bit;
  }
  gamepad?.buttons.forEach((b, i) => {
    if (b.pressed) mask |= standard[i] ?? 0;
  });
  // Im Browser zeigt die positive Y-Achse nach unten, bei XInput nach oben.
  sample.setUint16(0, mask, true);
  sample.setInt16(2, axis(pressed("KeyD") - pressed("KeyA") || gamepad?.axes[0]), true);
  sample.setInt16(4, axis(pressed("KeyW") - pressed("KeyS") || -gamepad?.axes[1]), true);
  if (pong) {
    if (local && !joined) sample.setInt8(6, pressed("ArrowUp") - pressed("ArrowDown"));
    return;
  }
  sample.setInt16(6, axis(gamepad?.axes[2]), true);
  sample.setInt16(8, axis(-gamepad?.axes[3]), true);
  sample.setUint8(10, trigger(gamepad?.buttons[6]));
  sample.setUint8(11, trigger(gamepad?.buttons[7]));
}

function transmit() {
  if (socket?.readyState !== WebSocket.OPEN || socket.bufferedAmount > 512) return;
  const now = performance.now();
  const data = new Uint8Array(pong ? 7 : 12);
  if (enabled && document.hasFocus() && !document.hidden && lastFrame && now - lastFrame < 800) {
    const gamepad = Array.from(navigator.getGamepads?.() ?? []).find((g) => g?.mapping === "standard" && g.connected !== false);
    readInput(new DataView(data.buffer), gamepad);
  }
  // Änderungen sofort senden, gehaltene Eingaben vor dem 250-ms-Timeout auffrischen.
  if (lastInput?.length === data.length && now - lastSent < 80 && data.every((v, i) => v === lastInput[i])) return;
  socket.send(data);
  lastInput = data;
  lastSent = now;
}

async function draw(client, data, number) {
  let image;
  try {
    image = await createImageBitmap(data);
    if (client !== socket || client.readyState !== WebSocket.OPEN) return;
    if (number > lastDrawn) {
      if (picture.width !== image.width || picture.height !== image.height) {
        picture.width = image.width;
        picture.height = image.height;
      }
      ctx.drawImage(image, 0, 0);
      metrics?.drawn();
      lastDrawn = number;
      lastFrame = performance.now();
      if (!get("panel").hidden) panel("");
    }
    client.send(new Uint8Array([0]));
  } catch {
    client.close();
  } finally {
    image?.close();
  }
}

// Spielton erst nach Freigabe und einem Klick empfangen. Der separate
// Tonkanal gehört zu diesem Platz und endet mit seiner Controller-Verbindung.
const sound = get("sound");
let ticket;
let playback;

function stopAudio() {
  const active = playback;
  playback = undefined;
  active?.channel.close();
  if (active) void active.context.close();
  sound.textContent = "Ton an";
  sound.setAttribute("aria-pressed", "false");
}

function resetAudio() {
  stopAudio();
  ticket = undefined;
  sound.hidden = true;
}

function playChunk(active, data) {
  if (active !== playback || data.byteLength !== 960) return;
  const { context, channel } = active;
  if (channel.readyState !== WebSocket.OPEN) return;
  channel.send(new Uint8Array([0]));
  const now = context.currentTime;
  if (context.state !== "running" || active.next > now + 0.1) return;
  const buffer = context.createBuffer(1, 480, 24000);
  const values = buffer.getChannelData(0);
  const samples = new DataView(data);
  for (let i = 0; i < values.length; i++) values[i] = samples.getInt16(i * 2, true) / 32768;
  const source = context.createBufferSource();
  source.buffer = buffer;
  source.connect(context.destination);
  if (active.next <= now) active.next = now + 0.035;
  source.start(active.next);
  active.next += buffer.duration;
}

function startAudio() {
  if (!ticket || playback || document.hidden) return;
  try {
    const url = new URL("/sound", location.href);
    url.protocol = "wss:";
    const context = new AudioContext({ latencyHint: "interactive" });
    const channel = new WebSocket(url);
    const active = { context, channel, next: 0 };
    playback = active;
    const failed = () => {
      if (active !== playback) return;
      stopAudio();
      sound.textContent = "Ton erneut starten";
    };
    void context.resume().catch(failed);
    channel.binaryType = "arraybuffer";
    channel.onopen = () => {
      if (active !== playback) return;
      channel.send(ticket);
      sound.textContent = "Ton aus";
      sound.setAttribute("aria-pressed", "true");
    };
    channel.onmessage = ({ data }) => playChunk(active, data);
    channel.onclose = failed;
  } catch {
    stopAudio();
    sound.textContent = "Ton nicht verfügbar";
  }
}

sound.onclick = () => {
  if (playback) stopAudio();
  else startAudio();
  sound.blur();
};

function connect() {
  resetAudio();
  socket?.close();
  lastInput = undefined;
  full = false;
  lastFrame = 0;
  joined = false;
  enabled = false;
  held.clear();
  pad.hidden = true;
  get("teams").hidden = true;
  panel("Warte auf das erste Bild …");
  const url = new URL("/pad", location.href);
  url.protocol = "wss:";
  const client = new WebSocket(url);
  socket = client;
  client.onmessage = ({ data }) => {
    if (socket !== client) return;
    if (data instanceof Blob) {
      metrics?.received(data.size);
      return void draw(client, data, ++sequence);
    }
    if (data === "full") {
      full = true;
      return;
    }
    if (data.startsWith("audio:")) {
      ticket = data.slice(6);
      sound.hidden = false;
      return;
    }
    if (data.startsWith("info:")) {
      get("score").textContent = data.slice(5);
      return;
    }
    if (data === "alone" || data === "joined") {
      joined = data === "joined";
    } else {
      local = data.endsWith(":host");
      pong = data.startsWith("pong:");
      const player = /^split:([2-4]):guest$/.exec(data)?.[1];
      document.body.classList.toggle("split", !!player);
      get("game").textContent = player ? "Split-Screen · Spieler " + player : pong ? "Doppel-Pong" : "Gemeinsam spielen";
      document.title = get("game").textContent + " · GameTunnel";
      document.body.classList.add("live");
      get("teams").hidden = !pong;
      pad.hidden = pong || local;
      setEnabled(pong);
      if (!pong) panel("Warte auf das Spiel. Der Host muss ins Spielfenster wechseln.");
    }
    controls();
  };
  client.onclose = () => {
    if (client !== socket) return;
    metrics?.reset();
    resetAudio();
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    document.body.classList.remove("live");
    get("connection").textContent = "Getrennt";
    pad.hidden = true;
    ctx.clearRect(0, 0, picture.width, picture.height);
    panel(
      full ? "Dieser Platz ist schon in einem anderen Tab belegt." : "Die Verbindung ist beendet. Prüfe, ob die Einladung noch gilt.",
      true,
    );
  };
}

window.addEventListener("keydown", (e) => {
  if (e.altKey || e.ctrlKey || e.metaKey || !enabled) return;
  if (e.target instanceof HTMLButtonElement && e.code === "Enter") return;
  if (!buttons.has(e.code) && !["KeyW", "KeyS", "KeyA", "KeyD"].includes(e.code)) return;
  e.preventDefault();
  if (e.repeat) return;
  held.add(e.code);
  transmit();
});
window.addEventListener("keyup", (e) => {
  if (held.delete(e.code)) transmit();
});
function suspend() {
  held.clear();
  if (!pong) {
    setEnabled(false);
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
  }
  else transmit();
}
window.addEventListener("blur", suspend);
document.addEventListener("visibilitychange", () => {
  metrics?.reset();
  if (document.hidden) {
    suspend();
    stopAudio();
  }
});
window.addEventListener("pagehide", () => {
  resetAudio();
  socket?.close();
});
pad.onclick = () => {
  setEnabled(!enabled);
  pad.blur();
};
get("retry").onclick = connect;
expand.hidden = !document.fullscreenEnabled;
expand.onclick = () => {
  expand.blur();
  if (!pad.hidden && !enabled) setEnabled(true);
  void document.documentElement.requestFullscreen({ navigationUI: "hide" }).catch(() => {
    expand.title = "Vollbild im Browser nicht verfügbar";
  });
};
get("shrink").onclick = () => {
  get("shrink").blur();
  if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
};
document.addEventListener("fullscreenchange", () => expand.setAttribute("aria-pressed", String(!!document.fullscreenElement)));
setInterval(() => {
  metrics?.update();
  if (socket?.readyState === WebSocket.OPEN && lastFrame && performance.now() - lastFrame >= 1200 && get("panel").hidden) {
    suspend();
    panel(pong ? "Warte auf den Host …" : "Bild pausiert. Der Host muss ins Spiel wechseln.");
  }
  transmit();
}, 16);
connect();
