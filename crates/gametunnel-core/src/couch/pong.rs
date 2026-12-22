//! Lokales Doppel-Pong. Die Spielregeln kennen weder Netzwerk noch Bildschirmaufnahme.
//! Beide Seiten halten den Ball gemeinsam zwölf Schläge lang im Spiel.
use std::time::Duration;

const WIDTH: usize = 640;
const HEIGHT: usize = 360;
const CENTER: f32 = HEIGHT as f32 / 2.;
const HALF: f32 = 34.;
const HIT: f32 = 49.;
const GOAL: u8 = 12;
const CYAN: [u8; 3] = [58, 232, 240];
const RED: [u8; 3] = [255, 115, 98];
const GOLD: [u8; 3] = [255, 218, 92];

pub(super) struct Pong {
    pads: [f32; 2],
    ball: [f32; 2],
    speed: [f32; 2],
    hits: u8,
    wait: f32,
    serve: f32,
}

impl Default for Pong {
    fn default() -> Self {
        Self {
            pads: [CENTER; 2],
            ball: [320., CENTER],
            speed: [215., 127.],
            hits: 0,
            wait: 1.5,
            serve: 1.,
        }
    }
}

impl Pong {
    pub fn tick(&mut self, axes: [f32; 2], elapsed: Duration) {
        let mut dt = elapsed.as_secs_f32().min(0.10);
        while dt > 0. {
            let slice = dt.min(1. / 120.);
            self.step(axes, slice);
            dt -= slice;
        }
    }

    fn step(&mut self, axes: [f32; 2], dt: f32) {
        for (pad, axis) in self.pads.iter_mut().zip(axes) {
            *pad = (*pad - axis * 305. * dt).clamp(HALF + 10., 350. - HALF);
        }
        if self.wait > 0. {
            self.wait -= dt;
            if self.wait <= 0. {
                self.hits = 0;
            }
            return;
        }
        let [x, y] = &mut self.ball;
        let [vx, vy] = &mut self.speed;
        *x += *vx * dt;
        *y += *vy * dt;
        if *y < 16. || *y > 344. {
            *y = y.clamp(16., 344.);
            *vy = -*vy;
        }
        let side = usize::from(*vx > 0.);
        let distance = if side == 0 { *x } else { WIDTH as f32 - *x };
        let offset = *y - self.pads[side];
        if distance <= HIT && distance > HIT - 5. && offset.abs() < HALF + 5. {
            *vx = -vx.signum() * (vx.abs() + 16.).min(390.);
            *vy = (offset * 6.0 + *vy * 0.28).clamp(-245., 245.);
            self.hits += 1;
        }
        if distance < -6. || self.hits == GOAL {
            self.wait = if self.hits == GOAL { 3. } else { 1.5 };
            self.serve = -self.serve;
            self.ball = [320., CENTER];
            self.speed = [215. * self.serve, -127.];
        }
    }

    pub fn caption(&self) -> String {
        if self.hits == GOAL {
            "Geschafft! 12 Ballwechsel".into()
        } else if self.wait > 0. {
            "Gleich geht’s los …".into()
        } else {
            format!("{} von 12 Ballwechseln", self.hits)
        }
    }

    pub fn picture(&self) -> Option<Vec<u8>> {
        let mut court = Court::new();
        for (i, color) in [CYAN, RED].into_iter().enumerate() {
            let x = if i == 0 { 32 } else { 596 };
            let y = self.pads[i] as i32 - HALF as i32;
            court.rect(x - 4, y - 3, 20, 74, [26, 43, 65]);
            court.rect(x, y, 12, 68, color);
            court.rect(x + 3, y + 3, 4, 62, [237, 249, 245]);
        }
        for i in 0..GOAL {
            let color = if i < self.hits { GOLD } else { [53, 65, 95] };
            court.rect(201 + i32::from(i) * 20, 26, 16, 6, color);
        }
        for j in (0..5).rev() {
            let color = if j == 0 {
                GOLD
            } else {
                [156 - j * 25, 118 - j * 18, 64]
            };
            let size = 14 - 2 * i32::from(j);
            let dir = if self.wait > 0. {
                0.
            } else {
                f32::from(j) * 0.043
            };
            let [x, y] = self.ball;
            court.rect(
                (x - self.speed[0] * dir) as i32 - size / 2,
                (y - self.speed[1] * dir) as i32 - size / 2,
                size,
                size,
                color,
            );
        }
        court.rect(
            self.ball[0] as i32 - 5,
            self.ball[1] as i32 - 5,
            6,
            6,
            [255, 255, 225],
        );
        let mut jpeg = Vec::new();
        jpeg_encoder::Encoder::new(&mut jpeg, 84)
            .encode(
                &court.0,
                WIDTH as u16,
                HEIGHT as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .ok()?;
        Some(jpeg)
    }
}

struct Court(Vec<u8>);

impl Court {
    fn new() -> Self {
        let mut c = Self([10, 16, 34].repeat(WIDTH * HEIGHT));
        for x in (0..640).step_by(32) {
            for y in (20..360).step_by(32) {
                c.rect(x, y, 2, 2, [36, 47, 70]);
            }
        }
        for y in (48..330).step_by(20) {
            c.rect(318, y, 4, 10, [58, 69, 100]);
        }
        for y in [4, 350] {
            c.rect(8, y, 312, 6, [33, 103, 127]);
            c.rect(320, y, 312, 6, [122, 60, 74]);
        }
        c
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: [u8; 3]) {
        for row in y.max(0)..(y + h).min(HEIGHT as i32) {
            for col in x.max(0)..(x + w).min(WIDTH as i32) {
                let index = (row as usize * WIDTH + col as usize) * 3;
                self.0[index..index + 3].copy_from_slice(&color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_players_share_a_goal_and_can_replay() {
        let mut game = Pong::default();
        for _ in 0..4000 {
            let axes = game.pads.map(|p| ((p - game.ball[1]) / 12.).clamp(-1., 1.));
            game.tick(axes, Duration::from_secs_f32(1. / 60.));
            if game.hits == GOAL {
                break;
            }
        }
        assert_eq!(game.hits, GOAL);
        for _ in 0..32 {
            game.tick([0., 0.], Duration::from_millis(100));
        }
        assert_eq!(game.hits, 0);
        assert!(game.picture().unwrap().starts_with(&[255, 216]));
    }

    #[test]
    fn missing_the_ball_starts_another_round() {
        let mut game = Pong {
            wait: 0.,
            ball: [34., 20.],
            speed: [-260., 130.],
            hits: 8,
            ..Default::default()
        };
        for _ in 0..3 {
            game.tick([0., 0.], Duration::from_millis(100));
        }
        assert!(game.wait > 0.);
        assert_eq!(game.ball, [320., CENTER]);
    }
}
