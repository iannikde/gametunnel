// Prüft die Spielregeln ohne Browser, Netz und echte Wartezeit.
import assert from "node:assert/strict";
import test from "node:test";
import { createArena } from "../arena.mjs";

const right = { x: 1, y: 0, boost: false };
const still = { x: 0, y: 0, boost: false };

// Für längere Partien abwechselnd links und rechts in der freien Mittelbahn landen.
function practice() {
  const coordinates = [0.2, 0.5, 0.56, 0.5];
  let index = 0;
  const arena = createArena(() => coordinates[index++ % coordinates.length]);
  arena.join(0);
  return arena;
}

function collect(arena, count) {
  for (let i = 0; i < count; i++) {
    arena.input(0, { ...right, x: i % 2 === 0 ? 1 : -1 });
    arena.tick(1.5);
  }
}

test("Allein üben, bei Beitritt neu starten und erst nach drei Sekunden losfliegen", () => {
  const arena = practice();
  collect(arena, 100);
  assert.equal(arena.snapshot().phase, "warmup");
  assert.equal(arena.snapshot().players[0].score, 99);
  arena.join(1);
  assert.deepEqual(
    arena.snapshot().players.map((p) => p.score),
    [0, 0],
  );
  assert.deepEqual(arena.snapshot().star, { x: 480, y: 252 });
  arena.input(0, { ...right, boost: true });
  for (const seconds of [3, 2, 1]) {
    assert.equal(arena.snapshot().phase, "countdown");
    assert.equal(arena.snapshot().countdown, seconds);
    arena.tick(1);
  }
  const start = arena.snapshot();
  assert.equal(start.phase, "playing");
  assert.equal(start.countdown, 0);
  assert.equal(start.players[0].cooldown, 0);
  assert.equal(start.players[0].x, 185);
  arena.tick(0.1);
  assert.ok(arena.snapshot().players[0].x > 185);
  arena.leave(0);
  assert.equal(arena.snapshot().phase, "warmup");
  assert.equal(arena.snapshot().players[0], null);
  assert.equal(arena.snapshot().players[1].x, 775);
});

test("Sieben Fänge gewinnen, Revanche erfordert die Zustimmung beider Spieler", () => {
  const arena = practice();
  arena.join(1);
  arena.tick(3);
  collect(arena, 7);
  const result = arena.snapshot();
  assert.equal(result.phase, "finished");
  assert.equal(result.winner, 0);
  assert.deepEqual(
    result.players.map((p) => p.score),
    [7, 0],
  );
  arena.input(1, { ...right, boost: true });
  arena.tick(2);
  assert.deepEqual(arena.snapshot(), result);
  arena.rematch(1);
  arena.rematch(1);
  assert.equal(arena.snapshot().phase, "finished");
  assert.equal(arena.snapshot().players[1].ready, true);
  arena.rematch(0);
  const restart = arena.snapshot();
  assert.equal(restart.phase, "countdown");
  assert.equal(restart.winner, null);
  assert.ok(restart.players.every((p) => p.score === 0 && !p.ready));
});

test("Gleichzeitige Fänge geben nur einen Punkt und bevorzugen keinen Platz", () => {
  for (const rand of [0.1, 0.9]) {
    const arena = createArena(() => rand);
    arena.join(0);
    arena.join(1);
    arena.tick(3);
    arena.input(0, right);
    arena.input(1, { ...right, x: -1 });
    arena.tick(1.3);
    const { players, star } = arena.snapshot();
    assert.deepEqual(
      players.map((p) => p.score),
      rand < 0.5 ? [1, 0] : [0, 1],
    );
    assert.notDeepEqual(star, { x: 480, y: 252 });
  }
});

test("Auch bei ungünstigem Zufall landet der nächste Stern frei und außer Reichweite", () => {
  const arena = createArena(() => 0.5);
  arena.join(0);
  arena.join(1);
  arena.tick(3);
  arena.input(0, right);
  arena.tick(1.2);
  const { players, star, rocks } = arena.snapshot();
  assert.equal(players[0].score, 1);
  assert.ok(players.every((p) => Math.hypot(star.x - p.x, star.y - p.y) >= 180));
  assert.ok(rocks.every((rock) => Math.hypot(star.x - rock.x, star.y - rock.y) >= rock.r + 18 + 16));
});

test("Ein kurzer Boost bleibt nach dem Loslassen aktiv und lädt zwei Sekunden", () => {
  const arena = practice();
  arena.input(0, { ...right, boost: true });
  arena.input(0, still);
  arena.tick(0.1);
  const p = arena.snapshot().players[0];
  assert.ok(p.x > 240 && p.boost > 0);
  arena.input(0, { x: -1, y: 0, boost: true });
  assert.equal(arena.snapshot().players[0].vx, p.vx);
  arena.tick(1.9);
  assert.equal(arena.snapshot().players[0].cooldown, 0);
  arena.input(0, { x: -1, y: 0, boost: true });
  assert.ok(arena.snapshot().players[0].vx < 0);
});

test("Weder ungültige Eingaben noch schnelles Fliegen überschreiten die Spielfeldgrenzen", () => {
  const arena = practice();
  arena.input(0, { x: 99, y: NaN, boost: true });
  arena.tick(1);
  assert.equal(arena.snapshot().players[0].x, 185);
  arena.input(0, { x: 1, y: -1, boost: true });
  let touchedRock = false;
  for (let frame = 0; frame < 300; frame++) {
    arena.tick(1 / 60);
    const { players, rocks } = arena.snapshot();
    const p = players[0];
    assert.ok(p.x >= 18 && p.x <= 942 && p.y >= 18 && p.y <= 486);
    for (const rock of rocks) {
      const gap = Math.hypot(p.x - rock.x, p.y - rock.y) - rock.r - 18;
      assert.ok(gap > -1e-8);
      if (Math.abs(gap) < 1e-8) touchedRock = true;
    }
  }
  assert.ok(touchedRock);
});
