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
let lastDecoded = 0;
let sequence = 0;
let full = false;
let paused = false;
let waitForRelease = false;
const statistics = get("statistics");
const profiles = {
  high: { label: "Hohe Qualität", resolution: "p1080", fps: "60" },
  balanced: { label: "Ausgeglichen", resolution: "p720", fps: "60" },
  saver: { label: "Datensparend", resolution: "p540", fps: "30" },
  auto: { label: "Automatisch", resolution: "auto", fps: "auto" },
};
const metrics = streamMetrics();

function profileLabel(name) {
  const { label, resolution, fps } = profiles[name];
  return name === "auto" ? label : `${label} · ${resolution.slice(1)}p · ${fps} FPS`;
}

// Nur ein am Gast tatsächlich erreichtes Bildformat fest empfehlen.
// Bei einem kleineren Ausschnitt oder wechselnder Verbindung adaptiv bleiben.
function recommend({ fps, ping, height }, target) {
  if (ping === null || ping > 110 || fps < 27 || height < 540) return "auto";
  if (ping <= 45 && fps >= 55 && height >= 1080) return "high";
  if (ping <= 65 && fps >= 55 && height >= 720) return "balanced";
  if (target === "30" && height >= 720 && ping <= 65) return "auto";
  return "saver";
}

function quality({ fps, ping }, target) {
  const ratio = fps / (target === "auto" ? 30 : Number(target));
  if (ratio < 0.65 || ping > 110) return ["poor", "Schwach"];
  if (ping === null) return ["unknown", "Ping fehlt"];
  if (ratio < 0.9 || ping > 65) return ["fair", "Mäßig"];
  return ["good", "Gut"];
}

function streamMetrics() {
  const label = get("metrics");
  const report = get("report");
  const apply = get("apply");
  const repeat = get("repeat");
  const advice = get("recommendation");
  const route = { relay: "Relay", direct: "Direktverbindung", local: "Lokal", unknown: "Verbindung unklar" };
  const rate = new Intl.NumberFormat("de-DE", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
  const testDuration = 30_000;
  let info;
  let sample;
  let total;
  let choice;
  let lastShown = 0;
  let pending = false;
  let applied = false;

  function display(show) {
    statistics.setAttribute("aria-expanded", String(show));
    label.hidden = !show || !lastFrame || paused || document.hidden;
    report.hidden = !show || !choice;
  }

  function toggle() {
    display(statistics.getAttribute("aria-expanded") !== "true");
  }

  label.addEventListener("command", (event) => {
    if (event.command === "--toggle") toggle();
  });
  statistics.onclick = (event) => {
    if (!("commandForElement" in HTMLButtonElement.prototype)) toggle();
    // Nach einem Mausklick gehört Enter wieder dem Spiel.
    if (event.detail) statistics.blur();
  };

  function restart() {
    sample = undefined;
    choice = undefined;
    pending = applied = false;
    total = { elapsed: 0, frames: 0, bytes: 0, pingTime: 0, knownTime: 0, height: Infinity };
    report.hidden = true;
    apply.setAttribute("aria-disabled", "false");
    repeat.setAttribute("aria-disabled", "false");
    apply.textContent = "Empfehlung übernehmen";
    get("progress").textContent = "";
    get("values").textContent = "";
    get("details").textContent = "";
    get("route").textContent = "";
    get("quality").dataset.state = "unknown";
    get("quality").textContent = "Messung läuft";
  }

  function format({ fps, ping, bytes, elapsed }) {
    const latency = ping === null ? "–" : Math.round(ping) + " ms";
    const mbps = rate.format(bytes * 8 / (elapsed * 1000));
    return `${Math.round(fps)} FPS · Ping ${latency} · ${mbps} Mbit/s`;
  }

  function record(elapsed) {
    total.elapsed += elapsed;
    total.frames += sample.frames;
    total.bytes += sample.bytes;
    total.height = Math.min(total.height, sample.height);
    if (info.ping !== null) {
      total.knownTime += elapsed;
      total.pingTime += info.ping * elapsed;
    }
    const remaining = Math.ceil((testDuration - total.elapsed) / 1000);
    if (remaining > 0) {
      get("progress").textContent = `Test · noch ${remaining} s`;
      return;
    }
    const average = {
      ...total,
      fps: total.frames * 1000 / total.elapsed,
      ping: total.knownTime ? total.pingTime / total.knownTime : null,
    };
    choice = recommend(average, info.fps);
    get("average").textContent = `${quality(average, info.fps)[1]} · Ø ${format(average)}`;
    advice.textContent = "Empfehlung · " + profileLabel(choice);
    get("scope").textContent = pong
      ? "Pong hat eine feste Bildgröße. Das Profil gilt auch für künftige Runden."
      : "Das Profil gilt für alle Gäste und künftige Runden.";
  }

  function newSample(now) {
    return { start: now, frames: 0, bytes: 0, height: Infinity, gap: 0 };
  }

  // Von links nach rechts der Weg eines Bilds: Spiel, Host, Bildschirm des Gasts.
  function details() {
    const host = info.capture
      ? `Spiel ${info.capture.fps} FPS · Aufnahme ${info.capture.copy} ms · Komprimieren ${info.capture.encode} ms · `
      : "";
    return `${host}Längste Lücke ${Math.round(sample.gap)} ms`;
  }

  function update(next) {
    // Nur der Host bestätigt über den eigenen Testplatz die Berechtigung.
    const changed = !info || info.test !== next.test;
    if (changed || (!pending && (info.fps !== next.fps || info.resolution !== next.resolution))) restart();
    info = next;
    statistics.hidden = false;
    const show = changed ? info.test : statistics.getAttribute("aria-expanded") === "true";
    display(show);
    if (paused || document.hidden || !sample) return;
    // Intervalle über einen Tabwechsel verwerfen. Ältere Browser nutzen
    // visibilitychange und die monotone Uhr des aktuellen Intervalls.
    const visibility = performance.getEntriesByType("visibility-state").at(-1);
    const now = performance.now();
    const elapsed = now - sample.start;
    if (elapsed < 500) return;
    if (visibility?.startTime > sample.start || elapsed > 3000) {
      sample = undefined;
      return;
    }
    const live = { fps: sample.frames * 1000 / elapsed, ping: info.ping, bytes: sample.bytes, elapsed };
    if (info.test && !choice && info.path === "relay" && sample.frames) record(elapsed);
    const [state, text] = quality(live, info.fps);
    get("quality").dataset.state = state;
    get("quality").textContent = "● " + text;
    get("route").textContent = route[info.path];
    get("values").textContent = `${format(live)} · ${picture.width}×${picture.height}`;
    get("details").textContent = details();
    if (choice) get("progress").textContent = document.fullscreenElement ? "Ergebnis im Fenstermodus" : "Test fertig";
    report.hidden = !show || !choice;
    sample = newSample(now);
  }

  apply.onclick = (event) => {
    if (event.detail) apply.blur();
    if (!info?.test || !choice || pending || applied || socket.readyState !== WebSocket.OPEN) return;
    pending = true;
    apply.setAttribute("aria-disabled", "true");
    repeat.setAttribute("aria-disabled", "true");
    apply.textContent = "Übernehme …";
    socket.send("apply:" + choice);
  };

  repeat.onclick = (event) => {
    if (pending) return;
    restart();
    if (!event.detail) statistics.focus();
  };

  return {
    received(bytes) {
      if (!info || paused || document.hidden) return;
      sample ??= newSample(performance.now());
      sample.bytes += bytes;
    },
    drawn(now) {
      const gap = lastShown ? now - lastShown : 0;
      lastShown = now;
      if (!sample) return;
      sample.frames++;
      sample.gap = Math.max(sample.gap, gap);
      sample.height = Math.min(sample.height, picture.height);
    },
    update,
    result(message) {
      if (!pending) return;
      pending = false;
      applied = message === "applied:" + choice;
      if (applied) {
        info.fps = profiles[choice].fps;
        if (!pong) info.resolution = profiles[choice].resolution;
      }
      apply.setAttribute("aria-disabled", String(applied));
      repeat.setAttribute("aria-disabled", "false");
      apply.textContent = applied ? "Übernommen" : "Erneut übernehmen";
      advice.textContent = (applied ? "Aktiv · " : "Übernahme fehlgeschlagen · ") + profileLabel(choice);
    },
    interrupt() {
      sample = undefined;
      lastShown = 0;
      label.hidden = true;
    },
    reset() {
      restart();
      info = undefined;
      lastShown = 0;
      statistics.hidden = true;
      display(false);
    },
  };
}

function panel(message, retry = false) {
  get("panel").hidden = !message;
  get("message").textContent = message;
  get("retry").hidden = !retry;
}

function pause(value) {
  paused = value;
  held.clear();
  waitForRelease = true;
  lastDecoded = sequence;
  discard();
  lastFrame = 0;
  transmit();
  metrics.interrupt();
  ctx.clearRect(0, 0, picture.width, picture.height);
  if (playback) {
    for (const source of playback.sources) source.stop();
    playback.next = 0;
  }
  panel(paused ? "Der Host hat das Spiel pausiert" : "Warte auf das nächste Bild …");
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
  if (enabled && !paused && document.hasFocus() && !document.hidden && lastFrame && now - lastFrame < 800) {
    const gamepad = Array.from(navigator.getGamepads?.() ?? []).find((g) => g?.mapping === "standard" && g.connected !== false);
    if (waitForRelease) {
      waitForRelease = !!gamepad && (gamepad.axes.some((v) => Math.abs(v) > 0.25) || gamepad.buttons.some((b) => b.pressed || b.value > 0.12));
    }
    if (!waitForRelease) readInput(new DataView(data.buffer), gamepad);
  }
  // Änderungen sofort senden, gehaltene Eingaben vor dem 250-ms-Timeout auffrischen.
  if (lastInput?.length === data.length && now - lastSent < 80 && data.every((v, i) => v === lastInput[i])) return;
  socket.send(data);
  lastInput = data;
  lastSent = now;
}

// Fertige Bilder warten hier auf die nächste Ausgabe des Bildschirms. Kommen zwei
// kurz nacheinander an, sind so beide zu sehen. Sofort gezeichnet überdeckt das
// zweite das erste, und danach fehlt ein Bild.
const waiting = [];
let scheduled = false;
let shownAt = 0;
let backlog = 0;

function discard() {
  for (const image of waiting.splice(0)) image.close();
}

function schedule() {
  if (scheduled) return;
  scheduled = true;
  requestAnimationFrame((now) => {
    scheduled = false;
    present(now);
  });
}

function present(now) {
  if (!waiting.length) return;
  // Wartet eine halbe Sekunde lang immer noch ein zweites Bild, gleicht es keine
  // Schwankung mehr aus und ist nur noch Verzögerung.
  backlog = waiting.length > 1 ? backlog + 1 : 0;
  if (backlog > 30) {
    waiting.shift().close();
    backlog = 0;
  }
  // Schnelle Bildschirme zeigen ein zu frühes Bild sonst nur ganz kurz.
  if (waiting.length < 2 && now - shownAt < 10) return schedule();
  shownAt = now;
  const image = waiting.shift();
  if (picture.width !== image.width || picture.height !== image.height) {
    picture.width = image.width;
    picture.height = image.height;
  }
  ctx.drawImage(image, 0, 0);
  image.close();
  metrics.drawn(now);
  lastFrame = performance.now();
  if (!get("panel").hidden) panel("");
  if (waiting.length) schedule();
}

async function receive(client, data, number) {
  try {
    const image = await createImageBitmap(data);
    const current = client === socket && client.readyState === WebSocket.OPEN;
    // Vor dem Warten auf den Bildschirm bestätigen, sonst bremst es den Nachschub.
    if (current) client.send(new Uint8Array([0]));
    if (!current || paused || number <= lastDecoded) return image.close();
    lastDecoded = number;
    waiting.push(image);
    if (waiting.length > 2) waiting.shift().close();
    // Ein verdeckter Tab bekommt keine Ausgabe vom Bildschirm.
    if (document.hidden) present(performance.now());
    else schedule();
  } catch {
    client.close();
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
  if (paused || context.state !== "running" || active.next > now + 0.1) return;
  const buffer = context.createBuffer(1, 480, 24000);
  const values = buffer.getChannelData(0);
  const samples = new DataView(data);
  for (let i = 0; i < values.length; i++) values[i] = samples.getInt16(i * 2, true) / 32768;
  const source = context.createBufferSource();
  active.sources.add(source);
  source.onended = () => active.sources.delete(source);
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
    const active = { context, channel, next: 0, sources: new Set() };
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
  metrics.reset();
  paused = waitForRelease = false;
  socket?.close();
  discard();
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
      if (paused) return client.send(new Uint8Array([0]));
      metrics.received(data.size);
      return void receive(client, data, ++sequence);
    }
    if (data === "paused" || data === "resumed") return pause(data === "paused");
    if (data.startsWith("stats:")) return metrics.update(JSON.parse(data.slice(6)));
    if (data.startsWith("applied:") || data === "apply-failed") return metrics.result(data);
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
      if (!local) client.send("stats");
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
    metrics.reset();
    resetAudio();
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    document.body.classList.remove("live");
    get("connection").textContent = "Getrennt";
    pad.hidden = true;
    discard();
    ctx.clearRect(0, 0, picture.width, picture.height);
    panel(
      full ? "Dieser Platz ist schon in einem anderen Tab belegt." : "Die Verbindung ist beendet. Prüfe, ob die Einladung noch gilt.",
      true,
    );
  };
}

window.addEventListener("keydown", (e) => {
  if (e.altKey || e.ctrlKey || e.metaKey) return;
  if (e.code === "F8" && !statistics.hidden) {
    e.preventDefault();
    if (!e.repeat) statistics.click();
    return;
  }
  if (!enabled || paused) return;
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
  metrics.interrupt();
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
  if (socket?.readyState === WebSocket.OPEN && lastFrame && performance.now() - lastFrame >= 1200 && get("panel").hidden) {
    suspend();
    panel(pong ? "Warte auf den Host …" : "Bild pausiert. Der Host muss ins Spiel wechseln.");
  }
  transmit();
}, 16);
connect();
