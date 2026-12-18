// Машины: модели и (позже) трафик. Здесь же будет загрузка готовых моделей.
use crate::world::rgb;
use macroquad::prelude::*;

pub type Quad = ([Vec3; 4], [Color; 4]);
// кузов собран из скруглённых сечений вдоль длины, не из коробок
pub fn car_model(body: u32) -> Vec<Quad> {
    let prof = [(0.0, 0.78), (0.08, 0.92), (0.22, 1.0), (0.31, 1.38), (0.42, 1.46), (0.56, 1.46), (0.66, 1.38), (0.77, 1.0), (0.9, 0.92), (1.0, 0.74)];
    let top = |t: f32| {
        let k = prof.windows(2).find(|w| t <= w[1].0).unwrap_or(&prof[8..10]);
        let u = ((t - k[0].0) / (k[1].0 - k[0].0)).max(0.0).min(1.0);
        k[0].1 + (k[1].1 - k[0].1) * u * u * (3.0 - 2.0 * u)
    };
    let sg = |v: f32| v.signum() * v.abs().powf(0.6667);
    let (n, m, y0) = (32usize, 24usize, 0.36f32);
    let mut q: Vec<Quad> = Vec::new();
    let pt = |i: usize, j: usize| -> (Vec3, Color) {
        let t = i as f32 / n as f32;
        let a = j as f32 / m as f32 * 6.2832;
        let (c, s) = (sg(a.cos()), sg(a.sin()));
        let tp = top(t);
        let w = 0.9 * (1.0 - 0.2 * (2.0 * t - 1.0).abs().powi(3)) * (1.0 - 0.1 * (1.0 - 4.0 * (t - 0.5) * (t - 0.5)).max(0.0) * 0.0);
        let y = y0 + (tp - y0) * (0.5 + 0.5 * s);
        let mut x = w * c;
        if tp > 1.0 { x *= 1.0 - 0.22 * ((y - 0.95) / (tp - 0.95)).max(0.0).min(1.0); }
        let z = (t - 0.5) * 4.5;
        let glass = y > 0.98 && t > 0.2 && t < 0.8 && (s < 0.8 || t < 0.33 || t > 0.64);
        let lamp = (t < 0.04 || t > 0.96) && x.abs() > 0.35 && y > 0.55 && y < 0.86;
        let col = if lamp { if t > 0.5 { 0xFFF4C8 } else { 0xE01818 } } else if s < -0.6 { 0x151515 } else if glass { 0x1C2630 } else { body };
        let shade = 0.62 + 0.38 * (0.5 + 0.5 * s).powf(0.8) + 0.12 * c.abs();
        (vec3(x, y, z), rgb(col, shade.min(1.15)))
    };
    for i in 0..n { for j in 0..m {
        let (a, b, c, d) = (pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1));
        q.push(([a.0, b.0, c.0, d.0], [a.1, b.1, c.1, d.1]));
    } }
    for (i, zc) in [(0usize, -2.25f32), (n, 2.25)] {
        let mid = vec3(0.0, (y0 + top(i as f32 / n as f32)) * 0.5, zc);
        for j in 0..m {
            let (a, b) = (pt(i, j), pt(i, j + 1));
            q.push(([mid, a.0, b.0, mid], [a.1, a.1, b.1, a.1]));
        }
    }
    // колёса: шина и диск
    for (x, z) in [(-0.8f32, -1.45f32), (0.8, -1.45), (-0.8, 1.45), (0.8, 1.45)] {
        let out = if x > 0.0 { 1.0 } else { -1.0 };
        let ring = |k: usize, dx: f32, r: f32| { let a = k as f32 / 14.0 * 6.2832; vec3(x + dx * out, 0.34 + a.sin() * r, z + a.cos() * r) };
        let tire = rgb(0x0E0E0E, 1.0);
        for k in 0..14 {
            q.push(([ring(k, -0.13, 0.34), ring(k + 1, -0.13, 0.34), ring(k + 1, 0.13, 0.34), ring(k, 0.13, 0.34)], [tire; 4]));
            q.push(([vec3(x + 0.13 * out, 0.34, z), ring(k, 0.13, 0.22), ring(k + 1, 0.13, 0.22), vec3(x + 0.13 * out, 0.34, z)], [rgb(0xB8BCC2, 1.0); 4]));
            q.push(([ring(k, 0.13, 0.34), ring(k + 1, 0.13, 0.34), ring(k + 1, 0.13, 0.22), ring(k, 0.13, 0.22)], [rgb(0x2A2A2A, 1.0); 4]));
        }
    }
    q
}


// Дальше сюда: загрузчик .obj/.glb и NPC-трафик (waypoint-сети по дорогам, светофоры, остановки).
