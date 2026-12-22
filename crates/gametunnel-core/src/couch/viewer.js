// Das Spiel bleibt auf dem Host. Der Browser erhält nur Bilder und die Belegung seines Platzes.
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
const standard = [4096, 8192, 16384, 32768, 256, 512, 0, 0, 32, 16, 0, 0, 1, 2, 4, 8];
let socket;
let local = false;
let pong = false;
let split = false;
let joined = false;
let enabled = false;
let lastFrame = 0;
let lastDrawn = 0;
let sequence = 0;
let full = false;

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
  } else if (local && split) {
    get("controls").textContent = "Das ist deine Vorschau. Spiele direkt im Spielfenster.";
  } else {
    get("controls").textContent =
      "Stick mit WASD, Steuerkreuz mit Pfeiltasten. Enter für Start, J K U I für A B X Y. Du kannst auch ein Gamepad anschließen. Vor dem Spielen alle Tasten loslassen.";
  }
}

function setEnabled(value) {
  enabled = value;
  pad.setAttribute("aria-pressed", String(value));
  pad.textContent = value ? "Controller pausieren" : "Controller aktivieren";
  held.clear();
  transmit();
}

function transmit() {
  if (socket?.readyState !== WebSocket.OPEN || socket.bufferedAmount > 512) return;
  const sample = new DataView(new ArrayBuffer(7));
  if (enabled && document.hasFocus() && !document.hidden && performance.now() - lastFrame < 800) {
    const pressed = (code) => Number(held.has(code));
    const gamepad = Array.from(navigator.getGamepads?.() ?? []).find((g) => g?.mapping === "standard");
    const axis = (value) => Math.round(Math.max(-1, Math.min(1, value || 0)) * 32767);
    let mask = 0;
    for (const [key, bit] of buttons) {
      if (local && pong && key.startsWith("Arrow")) continue;
      if (held.has(key)) mask |= bit;
    }
    gamepad?.buttons.forEach((b, i) => {
      if (b.pressed) mask |= standard[i] ?? 0;
    });
    sample.setUint16(0, mask, true);
    sample.setInt16(2, axis(pressed("KeyD") - pressed("KeyA") || gamepad?.axes[0]), true);
    sample.setInt16(4, axis(pressed("KeyW") - pressed("KeyS") || -gamepad?.axes[1]), true);
    if (pong && local && !joined) sample.setInt8(6, pressed("ArrowUp") - pressed("ArrowDown"));
  }
  socket.send(sample);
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

function connect() {
  socket?.close();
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
    if (data instanceof Blob) return void draw(client, data, ++sequence);
    if (data === "full") {
      full = true;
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
      const player = /^split:([1-4]):(?:guest|host)$/.exec(data)?.[1];
      split = !!player;
      document.body.classList.toggle("split", split);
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
  if (!pong) setEnabled(false);
  else transmit();
}
window.addEventListener("blur", suspend);
document.addEventListener("visibilitychange", () => {
  if (document.hidden) suspend();
});
window.addEventListener("pagehide", () => socket?.close());
pad.onclick = () => {
  setEnabled(!enabled);
  pad.blur();
};
get("retry").onclick = connect;
expand.hidden = !document.fullscreenEnabled;
expand.onclick = () => {
  expand.blur();
  if (document.fullscreenElement) void document.exitFullscreen();
  else void document.documentElement.requestFullscreen();
};
document.addEventListener("fullscreenchange", () => expand.setAttribute("aria-pressed", String(!!document.fullscreenElement)));
setInterval(() => {
  if (socket?.readyState === WebSocket.OPEN && lastFrame && performance.now() - lastFrame >= 1200 && get("panel").hidden) {
    suspend();
    panel(pong ? "Warte auf den Host …" : "Bild pausiert. Der Host muss ins Spiel wechseln.");
  }
  transmit();
}, 33);
connect();
