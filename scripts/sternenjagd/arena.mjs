// Simuliert eine gemeinsame Sternenjagd in Pixeln und Sekunden auf dem Server.
const WIDTH = 960;
const HEIGHT = 504;
const SHIP_RADIUS = 18;
const STAR_RADIUS = 16;
const GOAL = 7;
const ROCKS = [
  { x: 275, y: 128, r: 40 },
  { x: 664, y: 114, r: 33 },
  { x: 296, y: 390, r: 33 },
  { x: 685, y: 376, r: 40 },
];

const center = () => ({ x: WIDTH / 2, y: HEIGHT / 2 });
const distance = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);
const remaining = (time, dt) => (time - dt < 1e-9 ? 0 : time - dt);

function ship(slot) {
  return { x: slot === 0 ? 185 : WIDTH - 185, y: HEIGHT / 2, vx: 0, vy: 0, score: 0, boost: 0, cooldown: 0, ready: false };
}

function nextStar(players, random) {
  const clear = (point) =>
    players.every((p) => !p || distance(p, point) >= 180) &&
    ROCKS.every((rock) => distance(rock, point) >= rock.r + SHIP_RADIUS + STAR_RADIUS + 14);
  for (let i = 0; i < 24; i++) {
    const point = { x: 48 + Math.floor(random() * (WIDTH - 96)), y: 48 + Math.floor(random() * (HEIGHT - 96)) };
    if (clear(point)) return point;
  }
  // Zwei Schiffe können nie alle drei weit auseinanderliegenden Plätze blockieren.
  return [{ x: 64, y: 64 }, { x: WIDTH - 64, y: HEIGHT - 64 }, center()].find(clear);
}

function avoidRocks(p) {
  for (const rock of ROCKS) {
    const d = distance(p, rock);
    const radius = SHIP_RADIUS + rock.r;
    if (d >= radius) continue;
    // Den Flug am Rand entlang fortsetzen, nur die Bewegung ins Innere entfernen.
    const nx = (p.x - rock.x) / d;
    const ny = (p.y - rock.y) / d;
    p.x = rock.x + nx * radius;
    p.y = rock.y + ny * radius;
    const inward = Math.min(0, p.vx * nx + p.vy * ny);
    p.vx -= inward * nx;
    p.vy -= inward * ny;
  }
}

function accelerate(p, direction, slot) {
  // Der Impuls bleibt erhalten, auch wenn direkt danach die Taste losgelassen wird.
  let { x, y } = direction;
  const speed = Math.hypot(p.vx, p.vy);
  if (!x && !y) {
    x = speed > 1 ? p.vx / speed : slot === 0 ? 1 : -1;
    y = speed > 1 ? p.vy / speed : 0;
  }
  p.vx = 620 * x;
  p.vy = 620 * y;
  p.boost = 0.18;
  p.cooldown = 2;
}

function move(p, direction, dt) {
  if (!p.boost) {
    const response = 1 - Math.exp(-14 * dt);
    p.vx += (direction.x * 240 - p.vx) * response;
    p.vy += (direction.y * 240 - p.vy) * response;
    if (Math.abs(p.vx) < 0.1) p.vx = 0;
    if (Math.abs(p.vy) < 0.1) p.vy = 0;
  }
  p.boost = remaining(p.boost, dt);
  p.cooldown = remaining(p.cooldown, dt);
  p.x += p.vx * dt;
  p.y += p.vy * dt;
  avoidRocks(p);
  if (p.x < SHIP_RADIUS || p.x > WIDTH - SHIP_RADIUS) p.vx = 0;
  if (p.y < SHIP_RADIUS || p.y > HEIGHT - SHIP_RADIUS) p.vy = 0;
  p.x = Math.min(WIDTH - SHIP_RADIUS, Math.max(SHIP_RADIUS, p.x));
  p.y = Math.min(HEIGHT - SHIP_RADIUS, Math.max(SHIP_RADIUS, p.y));
}

export function createArena(random = Math.random) {
  let players = [null, null];
  let directions;
  let phase = "warmup";
  let countdown = 0;
  let winner = null;
  let star = center();

  function reset() {
    players = players.map((p, slot) => (p ? ship(slot) : null));
    directions = players.map(() => ({ x: 0, y: 0 }));
    phase = players.every(Boolean) ? "countdown" : "warmup";
    countdown = phase === "countdown" ? 3 : 0;
    winner = null;
    star = center();
  }

  function input(slot, command) {
    const p = players[slot];
    if (!p || phase === "finished" || !command) return;
    const { x, y, boost } = command;
    if (![-1, 0, 1].includes(x) || ![-1, 0, 1].includes(y) || typeof boost !== "boolean") return;
    const length = Math.hypot(x, y) || 1;
    directions[slot] = { x: x / length, y: y / length };
    if (boost && !p.cooldown && phase !== "countdown") accelerate(p, directions[slot], slot);
  }

  function step(dt) {
    if (phase === "countdown") {
      countdown = remaining(countdown, dt);
      if (!countdown) phase = "playing";
      return;
    }
    if (phase === "finished") return;
    const distances = players.map((p, slot) => {
      if (!p) return Infinity;
      move(p, directions[slot], dt);
      return distance(p, star);
    });
    const [left, right] = distances;
    if (Math.min(left, right) > SHIP_RADIUS + STAR_RADIUS) return;
    // Beide Schiffe erst bewegen. Bei einem Fotofinish hat keiner Vorrang.
    const slot = Math.abs(left - right) < 1e-6 ? Math.floor(random() * 2) : left < right ? 0 : 1;
    const p = players[slot];
    p.score = Math.min(99, p.score + 1);
    if (phase === "playing" && p.score === GOAL) {
      phase = "finished";
      winner = slot;
      return;
    }
    star = nextStar(players, random);
  }

  return {
    join(slot) {
      if (players[slot] !== null) return;
      players[slot] = ship(slot);
      reset();
    },
    leave(slot) {
      if (!players[slot]) return;
      players[slot] = null;
      reset();
    },
    input,
    rematch(slot) {
      if (phase !== "finished" || !players[slot]) return;
      players[slot].ready = true;
      if (players.every((p) => p.ready)) reset();
    },
    tick(dt) {
      // Kleine Schritte verhindern, dass ein schneller Boost ein Hindernis überspringt.
      while (dt > 1e-9) {
        const slice = Math.min(dt, 1 / 60);
        step(slice);
        dt -= slice;
      }
    },
    snapshot() {
      return {
        phase,
        countdown: Math.ceil(Math.max(0, countdown - 1e-9)),
        winner,
        players: players.map((p) => p && { ...p }),
        star: { ...star },
        rocks: ROCKS.map((rock) => ({ ...rock })),
      };
    },
  };
}
