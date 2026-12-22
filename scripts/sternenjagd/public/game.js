import { createArt } from "./art.js";
import { connect } from "./network.js";

const get = (id) => document.getElementById(id);
const space = get("space");
const art = createArt(space);
const message = get("message");
const again = get("again");
const sound = get("sound");
const expand = get("expand");
const boost = get("boost");
let state;
let slot;
let audio;
let muted = false;
let frame;
let skipped = false;

function enableAudio() {
  if (muted || !window.AudioContext) return;
  audio ??= new AudioContext();
  if (audio.state === "suspended") audio.resume().catch(() => {});
}

function tone(hz, delay = 0, duration = 0.1) {
  if (muted || audio?.state !== "running" || document.hidden) return;
  const wave = audio.createOscillator();
  const gain = audio.createGain();
  wave.type = "triangle";
  wave.frequency.value = hz;
  const start = audio.currentTime + delay;
  gain.gain.setValueAtTime(0.12, start);
  gain.gain.exponentialRampToValueAtTime(0.001, start + duration);
  wave.connect(gain).connect(audio.destination);
  wave.start(start);
  wave.stop(start + duration);
}

sound.onclick = () => {
  muted = !muted;
  sound.setAttribute("aria-pressed", String(!muted));
  sound.title = muted ? "Ton einschalten" : "Ton ausschalten";
  enableAudio();
  tone(720);
};
expand.hidden = !document.fullscreenEnabled;
expand.onclick = async () => {
  if (document.fullscreenElement) await document.exitFullscreen();
  else await document.documentElement.requestFullscreen();
};
document.addEventListener("fullscreenchange", () => {
  expand.setAttribute("aria-pressed", String(!!document.fullscreenElement));
  expand.title = document.fullscreenElement ? "Vollbild beenden" : "Vollbild";
});

function text(id, value) {
  const node = get(id);
  if (node.textContent !== value) node.textContent = value;
}

function notice(style, title = "", detail = "", action = "") {
  const className = "message " + style;
  if (
    message.className === className &&
    get("heading").textContent === title &&
    get("detail").textContent === detail &&
    again.textContent === action
  )
    return;
  if (message.className !== className) message.className = className;
  message.hidden = !title;
  text("heading", title);
  text("detail", detail);
  get("detail").hidden = !detail;
  again.hidden = !action;
  text("again", action);
}

function showRound({ phase, players, star, countdown, winner }) {
  const me = players[slot];
  const opponent = players[1 - slot];
  const name = "Spieler " + (2 - slot);
  const disabled = phase === "finished" || phase === "countdown";
  if (boost.disabled !== disabled) boost.disabled = disabled;
  const power = get("power");
  if (power.value !== 2 - me.cooldown) power.value = 2 - me.cooldown;
  players.forEach((p, index) => text("score" + index, String(p?.score ?? 0)));
  if (phase === "warmup") {
    const nearHint = (p) => Math.abs(p.x - 480) < 225 && p.y > 320;
    const style = nearHint(me) || nearHint(star) ? "warmup quiet" : "warmup";
    notice(style, "Warte auf " + name + " …", "Du kannst schon Sterne sammeln.");
  } else if (phase === "countdown") {
    notice("countdown", String(countdown));
  } else if (phase === "finished") {
    const title = winner === slot ? "Du hast gewonnen!" : name + " gewinnt!";
    const detail = me.ready ? "Warte auf " + name + " …" : opponent.ready ? name + " möchte eine Revanche." : "Noch eine Runde?";
    notice("finished", title, detail, me.ready ? "" : "Revanche");
  } else {
    notice("playing");
  }
}

function onState(next) {
  if (next.phase === "countdown" && next.countdown !== state?.countdown) tone(440);
  if (next.phase === "playing" && state?.phase === "countdown") tone(880, 0, 0.28);
  next.players.forEach((p, index) => {
    const before = state?.players[index];
    if (!p || !before) return;
    if (p.boost > before.boost && slot === index) tone(142, 0, 0.18);
    if (p.score > before.score) {
      art.collect(state.star);
      const note = slot === index ? 880 : 440;
      tone(note);
      tone(note * 1.5, 0.08, 0.2);
      if (next.winner === slot) tone(1760, 0.21, 0.4);
    }
  });
  state = next;
  showRound(state);
}

function onStatus(status, place) {
  slot = place;
  state = null;
  document.querySelector("main").classList.toggle("second", slot === 1);
  document.querySelector(".connection").classList.toggle("live", status === "live");
  for (const index of [0, 1]) {
    get("me" + index).hidden = index !== slot;
    text("score" + index, "0");
  }
  boost.disabled = true;
  if (status === "full") {
    text("ping", "Voll");
    notice("full", "Beide Plätze sind belegt", "Schließe überzählige Spiel-Tabs und versuche es erneut.", "Erneut versuchen");
  } else if (status === "live") {
    text("ping", "Online");
  } else {
    text("ping", "…");
    notice("offline", status === "offline" ? "Verbindung verloren" : "Verbinde …", "Das Spiel verbindet sich automatisch.");
  }
}

const server = connect({ onStatus, onState, onPing: (ms) => text("ping", ms + " ms") });
again.onclick = () => (state ? server.rematch() : server.retry());

const keys = ["KeyW", "KeyA", "KeyS", "KeyD", "ArrowLeft", "ArrowUp", "ArrowDown", "ArrowRight", "Space"];
const caps = [...document.querySelectorAll("kbd")];
const held = new Set();
let drag;
function steer(pulse = false) {
  const down = (key, alt) => Number(held.has(key) || held.has(alt));
  const x = drag ? drag.x : down("KeyD", "ArrowRight") - down("KeyA", "ArrowLeft");
  const y = drag ? drag.y : down("KeyS", "ArrowDown") - down("KeyW", "ArrowUp");
  server.input(x, y, pulse);
  caps.forEach((cap, i) => cap.classList.toggle("down", held.has(keys[i])));
}

window.addEventListener("keydown", (e) => {
  if (e.altKey || e.ctrlKey || e.metaKey || !keys.includes(e.code)) return;
  if (e.target instanceof HTMLButtonElement) {
    if (e.code === "Space") return;
    e.target.blur();
  }
  e.preventDefault();
  if (e.repeat) return;
  enableAudio();
  held.add(e.code);
  steer(e.code === "Space");
});
window.addEventListener("keyup", (e) => {
  if (held.delete(e.code)) steer();
});
document.addEventListener("pointerdown", enableAudio);
// Nach einem Klick gehört die Leertaste wieder dem Schiff. Tab und Enter bleiben nutzbar.
document.addEventListener("click", (e) => {
  if (e.detail > 0) e.target.closest("button")?.blur();
});
boost.onclick = () => steer(true);
space.onpointerdown = (e) => {
  if (e.button !== 0 || drag) return;
  space.setPointerCapture(e.pointerId);
  drag = { id: e.pointerId, startX: e.clientX, startY: e.clientY, x: 0, y: 0 };
  steer();
};
space.onpointermove = (e) => {
  if (e.pointerId !== drag?.id) return;
  const dx = e.clientX - drag.startX;
  const dy = e.clientY - drag.startY;
  const min = Math.max(6, Math.hypot(dx, dy) * 0.38);
  drag.x = Math.abs(dx) > min ? Math.sign(dx) : 0;
  drag.y = Math.abs(dy) > min ? Math.sign(dy) : 0;
  steer();
};
space.onlostpointercapture = (e) => {
  if (e.pointerId !== drag?.id) return;
  drag = null;
  steer();
};
function release() {
  held.clear();
  drag = null;
  steer();
}
window.addEventListener("blur", release);

// Bei verdecktem Spiel die Verbindung halten, aber keine Bilder berechnen.
function draw(now) {
  art.draw(state, slot, now);
  frame = requestAnimationFrame(draw);
}
function visibility() {
  cancelAnimationFrame(frame);
  if (document.hidden || skipped) release();
  else frame = requestAnimationFrame(draw);
}
space.parentElement.addEventListener("contentvisibilityautostatechange", (e) => {
  skipped = e.skipped;
  visibility();
});
document.addEventListener("visibilitychange", visibility);
visibility();
