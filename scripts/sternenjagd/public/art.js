// Kleine Pixelgrafiken für beide Piloten, das Spielfeld und die Anzeigen.
const pilots = [
  ["#53efff", "#22bde4", "#3570bf", "#bfffff"],
  ["#ff896c", "#fb564f", "#ae365c", "#ffdbc1"],
];
const gold = ["#ffda42", "#ffa51b", "#dd6418", "#fff89e"];
const star = [
  ".......h.......",
  "......hha......",
  "......haa......",
  ".....hwaaa.....",
  ".....haaaa.....",
  "hhhhhaaaaahhaaa",
  "chwaaaaaaaaabbc",
  ".chaaaaaaaabbc.",
  "..chaaaaaabbc..",
  "...haaaaaabb...",
  "...haaaaaabb...",
  "..haaaabbbabc..",
  "..haabbccbbbc..",
  "..abbc...cbbc..",
  ".abc.......cbc.",
];
const helmet = [
  ".....aaaaaa.....",
  "...ahhhhaaaab...",
  "..ahwwhaaaaaab..",
  ".ahwhhaaaaaaaab.",
  ".ahaaaddddddddc.",
  ".aaaddvvvvvvvvdd",
  "bbadvvwwhvvvvvvd",
  "hbadvwhvvvvvvvvv",
  "hbadvvvvvvvvcvvv",
  "bbadvvvvvvcccvvd",
  ".cabdvvvvvvvvvd.",
  ".cbaaddddddddb..",
  "..cbbbaaaaaab...",
  "...ddcbbbbcd....",
  "..abbbddddbbb...",
  ".ahaaacbbcaaab..",
];
const ship = [
  "...ddddd.............",
  "...dhabbd............",
  "....dwaabd...........",
  "....dwwaabd..........",
  ".dddddwhaabdddd......",
  ".dhacdbbbbbawwwdd....",
  "dabcdahhhdddddwwwdd..",
  "dbcdawaadvwwhbdwwaadd",
  "dvcdaaaadvhhhcdwaabbd",
  "dbcdhbbbcdddddwaabbdd",
  "dabcdbccccbbbbbbbdd..",
  ".dabcdbbbbbcccbdd....",
  ".dddddwhaabdddd......",
  "....dwwaabd..........",
  "....dwaabd...........",
  "...dhabbd............",
  "...ddddd.............",
];
const letters = {
  S: "01111 11000 11000 01110 00011 00011 11110",
  T: "11111 01110 01110 01110 01110 01110 01110",
  E: "11111 11000 11000 11110 11000 11000 11111",
  R: "11110 11011 11011 11110 11110 11011 11011",
  N: "11001 11101 11101 11111 10111 10111 10011",
  J: "01111 00011 00011 00011 00011 11011 01110",
  A: "01110 11011 11011 11111 11011 11011 11011",
  G: "01111 11000 11000 11011 11011 11011 01111",
  D: "11110 11011 11011 11011 11011 11011 11110",
};

function sprite(ctx, rows, colors, size, x, y) {
  const [a, b, c, h] = colors;
  const palette = { a, b, c, h, v: "#172448", d: "#070a21", w: "#ffffff" };
  rows.forEach((row, i) => {
    for (let j = 0; j < row.length; j++) {
      if (row[j] === ".") continue;
      ctx.fillStyle = palette[row[j]];
      ctx.fillRect(x + j * size, y + i * size, size, size);
    }
  });
}

function drawHeader() {
  const context = (id) => document.getElementById(id).getContext("2d");
  const ctx = context("logo");
  ctx.fillStyle = gold[1];
  ctx.fillRect(6, 23, 24, 4);
  ctx.fillRect(0, 31, 28, 4);
  ctx.fillStyle = gold[2];
  ctx.fillRect(11, 39, 13, 4);
  sprite(ctx, star, gold, 3, 14, 3);
  [..."STERNENJAGD"].forEach((letter, n) => {
    const [top, face, edge, shadow] = n < 7 ? ["#ffffff", "#f0f3ff", "#c5d3ff", "#505698"] : ["#fff688", "#ffd346", "#ffa62b", "#ac4131"];
    letters[letter].split(" ").forEach((row, i) => {
      for (let j = 0; j < 5; j++) {
        if (row[j] !== "1") continue;
        const x = 64 + n * 27 + j * 5 + 6 - i;
        ctx.fillStyle = shadow;
        ctx.fillRect(x, 12 + i * 5, 5, 5);
        ctx.fillStyle = i === 0 ? top : i >= 5 ? edge : face;
        ctx.fillRect(x, 8 + i * 5, 5, 5);
      }
    });
  });
  const right = context("pilot1");
  right.translate(48, 0);
  right.scale(-1, 1);
  sprite(right, helmet, pilots[1], 3, 0, 0);
  sprite(context("pilot0"), helmet, pilots[0], 3, 0, 0);
  sprite(context("goal"), star, gold, 2, 0, 0);
}

function glow(ctx, x, y, radius, color) {
  const gradient = ctx.createRadialGradient(x, y, 0, x, y, radius);
  gradient.addColorStop(0, color);
  gradient.addColorStop(1, "transparent");
  ctx.fillStyle = gradient;
  ctx.fillRect(x - radius, y - radius, radius * 2, radius * 2);
}

function glint(ctx, x, y, r, color) {
  ctx.fillStyle = color;
  ctx.fillRect(x - r, y, r * 2 + 1, 1);
  ctx.fillRect(x, y - r, 1, r * 2 + 1);
  ctx.fillStyle = "white";
  ctx.fillRect(x, y, 1, 1);
}

function rings(ctx, front) {
  for (let r = 83; r < 116; r++) {
    if ((r > 88 && r < 93) || r === 103 || r === 104 || (r > 110 && r < 115)) continue;
    ctx.fillStyle = r < 89 ? "#544491" : r < 103 ? "#8069b9" : "#b292cf";
    for (let i = 0; i <= 800; i++) {
      const t = (i / 800 + (front ? 0 : 1)) * Math.PI;
      const x = r * Math.cos(t);
      const y = r * 0.235 * Math.sin(t);
      ctx.fillRect(Math.round(31 + x - y * 0.32), Math.round(245 + y - x * 0.32), 1, 1);
    }
  }
}

function planet(ctx, cx, cy, r, colors, ringed) {
  glow(ctx, cx, cy, r * 1.65, ringed ? "#875cf2" : "#1987be");
  if (ringed) rings(ctx, false);
  for (let y = -r; y <= r; y++) {
    for (let x = -r; x <= r; x++) {
      const d = (x * x + y * y) / (r * r);
      if (d > 1) continue;
      const z = Math.sqrt(1 - d);
      const lat = Math.floor(y + (ringed ? 0.32 : -0.25) * x + z * r * 0.19);
      const band = Math.sin(lat * 0.32) + 0.55 * Math.cos(1.3 * lat);
      const light = (ringed ? 0.44 * x - 0.87 * y : -0.79 * x + 0.61 * y) / r;
      const value = 2.2 + light * 3.2 - z * 2.2 + band * 0.66;
      const index = d > 0.94 && light > 0.2 ? 6 : Math.max(0, Math.min(5, Math.floor(value)));
      ctx.fillStyle = colors[index];
      ctx.fillRect(cx + x, cy + y, 1, 1);
    }
  }
  if (ringed) rings(ctx, true);
}

function rock(ctx, { x, y, r }, random) {
  const rockColors = ["#100f2e", "#29254c", "#3b3667", "#534d86", "#726ca5", "#9d96c6", "#cec9e3"];
  const radius = r / 2;
  const seed = random() * 6;
  const pits = [
    [-0.25, -0.37, 0.26],
    [0.29, 0.21, 0.29],
    [-0.42, 0.25, 0.16],
    [0.35, -0.42, 0.13],
  ];
  for (let i = -22; i <= 22; i++) {
    for (let j = -22; j <= 22; j++) {
      const u = j / radius;
      const v = i / radius;
      const a = Math.atan2(v, u);
      const edge = 1 + 0.055 * Math.sin(5 * a + seed) + 0.036 * Math.cos(8 * a - seed);
      const d = Math.hypot(u, v) / edge;
      if (d > 1.04) continue;
      const facets = 0.36 * Math.sin(j * 0.56 + i * 0.23) + 0.45 * Math.sin(i * 0.83 + j * 0.2);
      let value = 3.4 - u * 1.33 - v * 1.9 + facets + random() * 0.45;
      for (const [px, py, size] of pits) {
        const dist = Math.hypot(u - px, v - py) / size;
        if (dist < 1.16) value = dist > 0.87 ? value + 1.15 : value - 2.7 + (v - py) / size;
      }
      if (d > 0.84) value = v + u < -0.5 ? 5.6 + random() : 1.4;
      const level = d > 0.96 ? 0 : Math.max(1, Math.min(6, Math.floor(value)));
      ctx.fillStyle = rockColors[level];
      ctx.fillRect(Math.round(x / 2) + j, Math.round(y / 2) + i, 1, 1);
    }
  }
  for (let n = 0; n < 12; n++) {
    const a = n * 2.4 + seed;
    const dist = radius + 3 + random() * 11;
    const size = (n % 3) + 1;
    const px = Math.round(x / 2 + Math.cos(a) * dist);
    const py = Math.round(y / 2 + Math.sin(a) * dist);
    ctx.fillStyle = rockColors[2];
    ctx.fillRect(px, py, size, size);
    ctx.fillStyle = rockColors[4];
    ctx.fillRect(px, py, size, 1);
  }
}

// Sternenstaub, Planeten und feste Hindernisse nur einmal pro Karte zeichnen.
function backdrop(rocks) {
  const canvas = document.createElement("canvas");
  canvas.width = 480;
  canvas.height = 252;
  const ctx = canvas.getContext("2d");
  let seed = 127;
  const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  ctx.fillStyle = "#0b0e2b";
  ctx.fillRect(0, 0, 480, 252);
  glow(ctx, 70, 30, 185, "#182e65");
  glow(ctx, 345, 160, 185, "#211751");
  for (let n = 0; n < 11500; n++) {
    const x = Math.floor(random() * 480);
    const spread = random() + random() + random() - 1.5;
    const y = Math.floor(215 - x * 0.42 + Math.sin(x / 32) * 9 + spread * 56);
    const size = 1 + Math.floor(random() * 5);
    ctx.fillStyle = x < 220 ? "#636bec0e" : "#b858e70e";
    ctx.fillRect(x, y, size, size);
  }
  for (let i = 0; i < 980; i++) {
    const x = Math.floor(random() * 480);
    const y = Math.floor(random() * 252);
    const color = ["#929dff", "#9cddff", "#f2cdff", "#ffd798"][i % 4];
    if (i % 61 === 0) glint(ctx, x, y, 2, color);
    else {
      ctx.fillStyle = color + (i % 4 === 0 ? "be" : "59");
      ctx.fillRect(x, y, 1, 1);
    }
  }
  for (const [x, y] of [
    [32, 60],
    [412, 178],
    [182, 38],
  ]) {
    for (let i = 0; i < 20; i++) {
      ctx.fillStyle = "rgba(146, 174, 255, " + (0.62 - i * 0.031) + ")";
      ctx.fillRect(x + i * 2, y - i, 2, 1);
    }
  }
  planet(ctx, 31, 245, 65, ["#191340", "#322265", "#453380", "#624599", "#8357b0", "#bd79ce", "#e49bdf"], true);
  planet(ctx, 454, 0, 43, ["#16224b", "#173665", "#184e80", "#256f9b", "#349abb", "#57bdc6", "#9ce0ed"], false);
  for (const item of rocks) rock(ctx, item, random);
  return canvas;
}

function drawShip(ctx, player, slot, position, local, time) {
  const colors = pilots[slot];
  const { x, y, angle } = position;
  const thrust = player.boost ? 44 : Math.hypot(player.vx, player.vy) > 10 ? 22 : 10;
  ctx.save();
  ctx.translate(Math.round(x), Math.round(y));
  ctx.rotate(angle);
  glow(ctx, -15, 0, 47, colors[0] + "68");
  const flame = thrust + Math.round(4 * Math.sin(time / 55));
  ctx.fillStyle = colors[1];
  ctx.fillRect(-24 - flame, -2, flame + 6, 5);
  ctx.fillRect(-21 - flame / 2, -5, flame / 2 + 5, 11);
  ctx.fillStyle = colors[3];
  ctx.fillRect(-23 - flame / 2, -2, flame / 2 + 7, 5);
  sprite(ctx, ship, colors, 2, -21, -17);
  ctx.restore();
  if (!local) return;
  const above = y > 54;
  const top = Math.round(above ? y - 43 : y + 42);
  ctx.textAlign = "center";
  ctx.font = "900 13px monospace";
  ctx.lineWidth = 3;
  ctx.strokeStyle = "#0a102c";
  ctx.strokeText("DU", Math.round(x), top + 5);
  ctx.fillStyle = colors[0];
  ctx.fillText("DU", Math.round(x), top + 5);
  for (let i = 0; i < 3; i++) {
    ctx.fillRect(Math.round(x) - 5 + i * 2, top + (above ? 1 : -1) * (9 + i * 2), 10 - i * 4, 2);
  }
}

function prize(ctx, { x, y }, time) {
  y += Math.round(Math.sin(time / 360) * 3);
  glow(ctx, x, y, 65, "#ffd13388");
  sprite(ctx, star, gold, 3, x - 22, y - 22);
  for (let i = 0; i < 4; i++) {
    const a = (i * Math.PI) / 2 + 0.65;
    const d = 33 + Math.sin(time / 300 + i) * 4;
    glint(ctx, Math.round(x + Math.cos(a) * d), Math.round(y + Math.sin(a) * d), 3 + Math.round(Math.sin(time / 180 + i) * 2), "#fff0a5");
  }
}

export function createArt(canvas) {
  drawHeader();
  const ctx = canvas.getContext("2d", { alpha: false });
  ctx.imageSmoothingEnabled = false;
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const positions = [null, null];
  let background;
  let previousTime = 0;
  let burst;
  let phase;

  function draw(state, slot, now) {
    if (!background && state) background = backdrop(state.rocks);
    if (!background) return;
    ctx.drawImage(background, 0, 0, canvas.width, canvas.height);
    if (!state) return;
    const time = reduced.matches ? 0 : now;
    if (state.phase !== "finished") prize(ctx, state.star, time);
    if (burst && now - burst.t < 500 && !reduced.matches) {
      const dt = (now - burst.t) / 500;
      for (let i = 0; i < 18; i++) {
        const r = (25 + dt * 70) * (1 - (i % 3) * 0.22);
        ctx.fillStyle = gold[i % gold.length];
        ctx.fillRect(burst.x + Math.cos(i * 2.4) * r, burst.y + Math.sin(i * 2.4) * r, 6 - dt * 6, 6 - dt * 6);
      }
    }
    const blend = 1 - Math.exp(-0.034 * (now - previousTime));
    state.players.forEach((p, index) => {
      if (!p) {
        ctx.save();
        ctx.globalAlpha = 0.34;
        ctx.translate(index === 0 ? 185 : 775, 252);
        ctx.rotate(Math.PI * index);
        ctx.setLineDash([6, 7]);
        ctx.strokeStyle = pilots[index][0];
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.arc(0, 0, 36, 0, Math.PI * 2);
        ctx.stroke();
        sprite(ctx, ship, pilots[index], 2, -21, -17);
        ctx.restore();
        return;
      }
      if (!positions[index] || state.phase !== phase) {
        positions[index] = { x: p.x, y: p.y, angle: Math.PI * index };
      }
      const pos = positions[index];
      pos.x += (p.x - pos.x) * blend;
      pos.y += (p.y - pos.y) * blend;
      pos.angle = Math.hypot(p.vx, p.vy) > 1 ? Math.atan2(p.vy, p.vx) : Math.PI * index;
      drawShip(ctx, p, index, pos, slot === index, time);
    });
    phase = state.phase;
    previousTime = now;
  }

  return {
    draw,
    collect(star) {
      burst = { ...star, t: performance.now() };
    },
  };
}
