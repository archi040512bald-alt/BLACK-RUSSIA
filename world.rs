use macroquad::models::Vertex;
use macroquad::prelude::*;
use crate::cars::CarModel;
use crate::settings::Settings;
use std::collections::HashMap;
use macroquad::window::miniquad::{UniformDesc, UniformType};
use macroquad::texture::{render_target_ex, RenderTargetParams};

const CH: f32 = 192.0;
const HALF: f32 = 4650.0; // ~86 км²
const K: f32 = 0.1;
pub enum Ev { None, Menu, Settings }
const CAR_SCALE: f32 = 1.4; // машина крупнее реальной для удобства
pub const SKY: Color = Color::new(0.62, 0.70, 0.80, 1.0);

// Full-frame post-processing pass. This is a real GPU shader pass over the
// rendered scene (not a setting-only placeholder). It deliberately stays
// GLES 2.0 / GLSL 100 compatible for Android devices.
const POST_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
varying highp vec2 uv;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    uv = texcoord;
}"#;

const POST_FRAGMENT: &str = r#"#version 100
precision mediump float;
varying highp vec2 uv;
uniform sampler2D Texture;
uniform vec4 Grade;       // saturation, contrast, exposure, vignette
uniform vec2 TexelSize;
uniform float Sharpness;
void main() {
    vec3 center = texture2D(Texture, uv).rgb;
    vec3 n = texture2D(Texture, uv + vec2(0.0, TexelSize.y)).rgb;
    vec3 s = texture2D(Texture, uv - vec2(0.0, TexelSize.y)).rgb;
    vec3 e = texture2D(Texture, uv + vec2(TexelSize.x, 0.0)).rgb;
    vec3 w = texture2D(Texture, uv - vec2(TexelSize.x, 0.0)).rgb;
    vec3 col = center + (center * 4.0 - n - s - e - w) * Sharpness;
    float luma = dot(col, vec3(0.2126, 0.7152, 0.0722));
    col = mix(vec3(luma), col, Grade.x);
    col = (col - vec3(0.5)) * Grade.y + vec3(0.5);
    col *= Grade.z;
    // Restrained edge falloff keeps the center clear and gives the frame depth.
    vec2 p = (uv - vec2(0.5)) * vec2(1.0, 0.88);
    float vig = smoothstep(0.22, 0.82, dot(p, p));
    col *= 1.0 - vig * Grade.w;
    gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}"#;

struct Rng(u32);
impl Rng {
    fn f(&mut self, a: f32, b: f32) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        a + (b - a) * (self.0 >> 8) as f32 / 16777216.0
    }
}
fn hash(x: i32, y: i32) -> f32 {
    let h = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263);
    ((h ^ (h >> 13)).wrapping_mul(1274126177) >> 8) as f32 / 16777216.0
}
fn noise(p: Vec2, s: f32) -> f32 {
    let q = p / s;
    let (i, j) = (q.x.floor() as i32, q.y.floor() as i32);
    let f = q - q.floor();
    let u = f * f * (vec2(3.0, 3.0) - 2.0 * f);
    let a = hash(i, j) + (hash(i + 1, j) - hash(i, j)) * u.x;
    let b = hash(i, j + 1) + (hash(i + 1, j + 1) - hash(i, j + 1)) * u.x;
    a + (b - a) * u.y
}
fn cell(p: Vec2, s: f32) -> (i32, i32) { ((p.x / s).floor() as i32, (p.y / s).floor() as i32) }

// Clip a world-space segment to a chunk rectangle. This prevents a road mesh
// from being assigned to only the chunk containing its midpoint.
fn clip_segment_rect(a: Vec2, b: Vec2, r: Rect) -> Option<(Vec2, Vec2)> {
    let d = b - a;
    let mut t0 = 0.0f32;
    let mut t1 = 1.0f32;
    for (p, q) in [
        (-d.x, a.x - r.x),
        ( d.x, r.x + r.w - a.x),
        (-d.y, a.y - r.y),
        ( d.y, r.y + r.h - a.y),
    ] {
        if p.abs() < 1.0e-6 {
            if q < 0.0 { return None; }
        } else {
            let t = q / p;
            if p < 0.0 { t0 = t0.max(t); } else { t1 = t1.min(t); }
            if t0 > t1 { return None; }
        }
    }
    Some((a + d * t0, a + d * t1))
}
fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(0.01)).max(0.0).min(1.0))
}
// плавная кривая через точки
fn spline(c: &[(f32, f32)]) -> Vec<Vec2> {
    let g = |i: i32| { let p = c[i.max(0).min(c.len() as i32 - 1) as usize]; vec2(p.0, p.1) };
    let mut out = Vec::new();
    for i in 0..c.len() as i32 - 1 {
        let (a, b, d, e) = (g(i - 1), g(i), g(i + 1), g(i + 2));
        let n = (b.distance(d) / 24.0).ceil() as i32;
        for k in 0..n {
            let t = k as f32 / n as f32;
            out.push(0.5 * (2.0 * b + (d - a) * t + (2.0 * a - 5.0 * b + 4.0 * d - e) * t * t + (3.0 * b - a - 3.0 * d + e) * t * t * t));
        }
    }
    out.push(g(c.len() as i32 - 1));
    out
}

struct Road { pts: Vec<Vec2>, w: f32, col: u32 }
#[derive(Clone, Copy)]
struct Bld { p: Vec2, ang: f32, w: f32, d: f32, h: f32, col: u32, roof: bool }
struct District { c: Vec2, rx: f32, ry: f32, ang: f32, style: usize }
impl District {
    fn inside(&self, p: Vec2) -> bool {
        let q = Vec2::from_angle(-self.ang).rotate(p - self.c);
        let wob = 0.6 + 0.8 * noise(p, 170.0); // рваный край
        (q.x / self.rx).powi(2) + (q.y / self.ry).powi(2) < wob * wob
    }
}

#[derive(Default)]
struct Map {
    roads: Vec<Road>, rivers: Vec<(Vec<Vec2>, f32)>, dist: Vec<District>,
    segs: HashMap<(i32, i32), Vec<(Vec2, Vec2, f32)>>, water: HashMap<(i32, i32), Vec<(Vec2, Vec2, f32)>>,
    blds: HashMap<(i32, i32), Vec<Bld>>, lights: Vec<Vec2>, poi: Vec<(Vec2, &'static str)>,
}
const LAKES: [(f32, f32, f32); 5] = [(-2300.0, -1500.0, 380.0), (2600.0, 2000.0, 520.0), (1700.0, -2500.0, 260.0), (-1100.0, 3100.0, 330.0), (3900.0, -600.0, 240.0)];
const NAMES: [(&str, f32, f32); 6] = [("Москва", 0.0, -300.0), ("Промышленный", -3100.0, -2900.0), ("Курортный", 3100.0, 2900.0),
    ("Военный", 3200.0, -2800.0), ("Студенческий", -2900.0, 2700.0), ("Портовый", 3500.0, 700.0)];

impl Map {
    // расстояние до края дороги или воды (отрицательное = внутри)
    fn near(g: &HashMap<(i32, i32), Vec<(Vec2, Vec2, f32)>>, p: Vec2) -> f32 {
        let (i, j) = cell(p, 192.0);
        let mut m = 200.0f32;
        for x in i - 1..=i + 1 { for y in j - 1..=j + 1 {
            if let Some(v) = g.get(&(x, y)) { for s in v { m = m.min(seg_dist(p, s.0, s.1) - s.2); } }
        } }
        m
    }

    // Маршрут строится по существующим дорожным точкам; вне дороги автомобиль не ведём.
    fn road_route(&self, start: Vec2, goal: Vec2) -> Option<Vec<Vec2>> {
        let mut nodes: Vec<Vec2> = Vec::new();
        let mut edges: Vec<Vec<(usize, f32)>> = Vec::new();
        let mut bins: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        let mut road_ranges: Vec<Vec<usize>> = Vec::new();
        for road in &self.roads {
            let mut ids = Vec::new();
            for p in &road.pts {
                let id = nodes.len();
                nodes.push(*p);
                edges.push(Vec::new());
                bins.entry(cell(*p, 36.0)).or_default().push(id);
                ids.push(id);
            }
            for w in ids.windows(2) {
                let len = nodes[w[0]].distance(nodes[w[1]]).max(0.1);
                edges[w[0]].push((w[1], len));
                edges[w[1]].push((w[0], len));
            }
            road_ranges.push(ids);
        }
        if nodes.is_empty() { return None; }
        // Соединяем близкие дорожные точки в перекрёстках.
        for i in 0..nodes.len() {
            let (cx, cy) = cell(nodes[i], 36.0);
            for x in cx-1..=cx+1 { for y in cy-1..=cy+1 {
                if let Some(ids) = bins.get(&(x,y)) {
                    for &j in ids {
                        if j > i {
                            let len = nodes[i].distance(nodes[j]);
                            if len < 24.0 {
                                edges[i].push((j,len.max(0.1)));
                                edges[j].push((i,len.max(0.1)));
                            }
                        }
                    }
                }
            }}
        }
        let nearest = |p: Vec2| -> usize {
            let mut best = 0usize;
            let mut bd = f32::MAX;
            for (i,q) in nodes.iter().enumerate() {
                let d = p.distance_squared(*q);
                if d < bd { bd=d; best=i; }
            }
            best
        };
        let src = nearest(start);
        let dst = nearest(goal);
        let mut dist = vec![f32::MAX; nodes.len()];
        let mut prev = vec![usize::MAX; nodes.len()];
        let mut used = vec![false; nodes.len()];
        dist[src] = 0.0;
        for _ in 0..nodes.len() {
            let mut u = usize::MAX;
            let mut best = f32::MAX;
            for i in 0..nodes.len() {
                if !used[i] && dist[i] < best { best=dist[i]; u=i; }
            }
            if u == usize::MAX || u == dst { break; }
            used[u] = true;
            for &(v,w) in &edges[u] {
                let nd = dist[u] + w;
                if nd < dist[v] { dist[v]=nd; prev[v]=u; }
            }
        }
        if src != dst && prev[dst] == usize::MAX { return None; }
        let mut ids = vec![dst];
        while *ids.last().unwrap() != src {
            let p = prev[*ids.last().unwrap()];
            if p == usize::MAX { return None; }
            ids.push(p);
        }
        ids.reverse();
        let mut route = Vec::with_capacity(ids.len()+2);
        route.push(start);
        route.extend(ids.into_iter().map(|i| nodes[i]));
        route.push(goal);
        Some(route)
    }

    fn water_dist(&self, p: Vec2) -> f32 {
        let mut m = Self::near(&self.water, p);
        for l in LAKES {
            let c = vec2(l.0, l.1);
            let d = p.distance(c) - l.2 * (0.45 + 1.1 * noise(p, l.2 * 0.55));
            let island = l.2 * 0.16 * (0.5 + noise(p, 60.0)) - p.distance(c + vec2(l.2 * 0.15, 0.0));
            m = m.min(d.max(island));
        }
        m
    }
    fn height(&self, p: Vec2) -> f32 {
        let hills = noise(p, 900.0) * 55.0 + noise(p, 300.0) * 14.0 - 22.0;
        let ravine = (1.0 - (noise(p, 520.0) - 0.5).abs() * 14.0).max(0.0) * 9.0;
        let flat = if self.dist.iter().any(|d| d.c.distance(p) < d.rx) { 0.35 } else { 1.0 };
        (hills.max(0.0) * flat - ravine * flat) * (self.water_dist(p) / 250.0).max(0.0).min(1.0)
    }
    fn color(&self, p: Vec2) -> u32 {
        let w = self.water_dist(p);
        if w < 0.0 { return 0x3F6F99; }
        if w < 9.0 { return 0xB5A77A; }
        if let Some(d) = self.dist.iter().find(|d| d.inside(p)) {
            return [0x8E8A84, 0x6F7F55, 0x7D7D7D, 0x718A45, 0x77706A, 0x96918A][d.style];
        }
        let lat = p.y + (noise(p, 1100.0) - 0.5) * 2600.0;
        let stops = [(-3600.0, 0xDDE3EAu32), (-1900.0, 0x4A6650), (0.0, 0x58803F), (3000.0, 0xA89A4E)];
        let mut c = stops[0].1;
        for s in stops.windows(2) {
            if lat > s[0].0 {
                let t = ((lat - s[0].0) / (s[1].0 - s[0].0)).min(1.0);
                let mix = |sh: u32| { let a = ((s[0].1 >> sh) & 255) as f32; let b = ((s[1].1 >> sh) & 255) as f32; ((a + (b - a) * t) as u32) << sh };
                c = mix(16) | mix(8) | mix(0);
            }
        }
        if self.forest(p) { c = (c >> 1) & 0x7F7F7F; c += 0x0C1A0C; }
        c
    }
    fn forest(&self, p: Vec2) -> bool { noise(p, 420.0) * 0.7 + noise(p, 110.0) * 0.3 > 0.55 && (noise(p, 260.0) - 0.5).abs() > 0.025 }

    fn road(&mut self, pts: Vec<Vec2>, w: f32, col: u32) {
        for s in pts.windows(2) { self.segs.entry(cell((s[0] + s[1]) * 0.5, 192.0)).or_default().push((s[0], s[1], w / 2.0)); }
        self.roads.push(Road { pts, w, col });
    }
    fn place(&mut self, b: Bld) -> bool {
        let r = b.w.max(b.d) * 0.55;
        if b.p.x.abs() > HALF || b.p.y.abs() > HALF || Self::near(&self.segs, b.p) < r + 7.0 || self.water_dist(b.p) < r + 8.0 { return false; }
        let (i, j) = cell(b.p, 96.0);
        for x in i - 1..=i + 1 { for y in j - 1..=j + 1 {
            if let Some(v) = self.blds.get(&(x, y)) { if v.iter().any(|o| o.p.distance(b.p) < r + o.w.max(o.d) * 0.55) { return false; } }
        } }
        self.blds.entry((i, j)).or_default().push(b);
        true
    }
    // кривая улица, растущая случайными шагами
    fn walk(&self, r: &mut Rng, d: usize, mut p: Vec2, mut a: f32) -> Vec<Vec2> {
        let mut v = vec![p];
        for _ in 0..24 {
            a += r.f(-0.33, 0.33);
            p += Vec2::from_angle(a) * 55.0;
            if !self.dist[d].inside(p) || self.water_dist(p) < 30.0 { break; }
            v.push(p);
        }
        v
    }

    fn new() -> Map {
        let mut m = Map::default();
        let mut r = Rng(7);
        // реки с притоками
        for (c, w) in [(&[(-4700.0, 900.0), (-3200.0, 1500.0), (-2100.0, 700.0), (-900.0, 620.0), (-250.0, 280.0), (500.0, 420.0), (900.0, 1300.0), (1900.0, 1150.0), (2600.0, 2000.0), (3300.0, 2500.0), (4700.0, 2300.0)][..], 55.0),
            (&[(-2300.0, -1500.0), (-2600.0, -600.0), (-1800.0, 100.0), (-2100.0, 700.0)][..], 18.0),
            (&[(1700.0, -2500.0), (2300.0, -1400.0), (1600.0, -500.0), (2100.0, 300.0), (1900.0, 1150.0)][..], 22.0)] {
            let pts = spline(c);
            for s in pts.windows(2) { m.water.entry(cell((s[0] + s[1]) * 0.5, 192.0)).or_default().push((s[0], s[1], w * (0.6 + noise(s[0], 200.0)))); }
            m.rivers.push((pts, w));
        }
        // трассы
        for c in [&[(0.0, -250.0), (-500.0, -1100.0), (-1500.0, -1900.0), (-2500.0, -2300.0), (-3300.0, -3200.0)][..],
            &[(300.0, -200.0), (1100.0, -1100.0), (2100.0, -1800.0), (3300.0, -2900.0), (4650.0, -3600.0)][..],
            &[(300.0, 100.0), (1300.0, 500.0), (2500.0, 500.0), (3500.0, 900.0), (3900.0, 1900.0), (3200.0, 2900.0)][..],
            &[(-200.0, 150.0), (-800.0, 1200.0), (-1900.0, 1700.0), (-2400.0, 2700.0), (-3600.0, 3500.0), (-4650.0, 3700.0)][..],
            &[(-3300.0, -3200.0), (-4000.0, -1400.0), (-3500.0, 400.0), (-3900.0, 2000.0), (-2900.0, 2800.0)][..],
            &[(3200.0, 2900.0), (1500.0, 3500.0), (-300.0, 3900.0), (-2900.0, 2800.0)][..]] {
            m.road(spline(c), 22.0, 0x34373C);
        }
        // кольцевая и развязки
        let ring: Vec<(f32, f32)> = (0..=18).map(|i| { let a = (i % 18) as f32 * 0.349; let q = 1750.0 + (hash(i % 18, 3) - 0.5) * 450.0; (a.cos() * q, a.sin() * q * 0.85) }).collect();
        m.road(spline(&ring), 24.0, 0x34373C);
        for c in [vec2(-900.0, -1520.0), vec2(1500.0, 620.0), vec2(2500.0, 500.0), vec2(-3500.0, 400.0)] {
            m.road((0..=24).map(|i| c + Vec2::from_angle(i as f32 * 0.2618) * 70.0).collect(), 12.0, 0x34373C);
        }
        // районы: город, центр, вытянутость, угол, стиль
        for (x, y, rx, ry, a, s) in [
            (-520.0, -330.0, 420.0, 300.0, 0.4, 0), (380.0, -450.0, 480.0, 270.0, -0.7, 5), (750.0, 50.0, 380.0, 260.0, 0.2, 0), (-750.0, 250.0, 430.0, 240.0, -0.3, 1),
            (-100.0, -1050.0, 600.0, 300.0, 1.4, 2), (1150.0, -600.0, 450.0, 250.0, -0.8, 1), (-1200.0, -600.0, 500.0, 280.0, 0.9, 4), (200.0, 900.0, 550.0, 320.0, 0.1, 2),
            (-700.0, 1050.0, 380.0, 250.0, 0.8, 3), (1200.0, 250.0, 420.0, 200.0, 0.3, 3),
            (-3300.0, -3200.0, 500.0, 330.0, 0.7, 5), (-2700.0, -2600.0, 600.0, 280.0, 0.7, 4), (-3800.0, -2700.0, 520.0, 300.0, -0.9, 4), (-2600.0, -3600.0, 480.0, 260.0, 0.2, 1), (-4000.0, -3600.0, 420.0, 280.0, 0.5, 3),
            (3200.0, 2900.0, 620.0, 260.0, -0.4, 5), (3900.0, 2900.0, 500.0, 220.0, -0.2, 3), (2500.0, 3100.0, 480.0, 300.0, 0.6, 3), (3700.0, 3600.0, 520.0, 250.0, 0.9, 2), (2900.0, 3700.0, 450.0, 240.0, -1.0, 0),
            (3300.0, -2900.0, 450.0, 400.0, 0.2, 5), (2800.0, -3400.0, 550.0, 260.0, -0.6, 1), (3900.0, -2500.0, 500.0, 300.0, 0.9, 4), (3800.0, -3600.0, 450.0, 300.0, 0.3, 1),
            (-2900.0, 2800.0, 500.0, 340.0, -0.5, 5), (-2300.0, 2300.0, 420.0, 280.0, 0.8, 2), (-3600.0, 2500.0, 480.0, 260.0, 0.2, 0), (-2800.0, 3600.0, 550.0, 250.0, -0.2, 1), (-1900.0, 3600.0, 400.0, 260.0, 0.5, 3),
            (3500.0, 800.0, 560.0, 300.0, 1.2, 5), (4100.0, 1300.0, 500.0, 260.0, 0.9, 4), (3000.0, 1100.0, 420.0, 240.0, -0.5, 1), (4100.0, 300.0, 460.0, 280.0, 0.4, 3)] {
            m.dist.push(District { c: vec2(x, y), rx, ry, ang: a, style: s });
        }
        // улицы: кривой хребет и неравные ответвления
        let mut streets = Vec::new();
        for d in 0..m.dist.len() {
            let (c, a, style) = (m.dist[d].c, m.dist[d].ang, m.dist[d].style);
            for dir in [0.0, 3.1416] {
                let spine = m.walk(&mut r, d, c, a + dir);
                let mut k = 1;
                while k + 1 < spine.len() {
                    let t = (spine[k + 1] - spine[k - 1]).normalize();
                    for side in [1.0, -1.0] {
                        let turn = t.y.atan2(t.x) + side * r.f(1.1, 2.0);
                        let b = m.walk(&mut r, d, spine[k], turn);
                        if b.len() > 2 { streets.push((b, style)); }
                    }
                    if k % 4 == 1 { m.lights.push(spine[k]); }
                    k += r.f(2.0, 4.5) as usize;
                }
                if spine.len() > 1 { streets.push((spine, style)); }
            }
        }
        // деревни: вытянуты вдоль своей дороги
        for (i, (x, y, a)) in [(-2000.0, -500.0, 1.3), (-1500.0, -2900.0, 0.2), (400.0, -2600.0, 1.0), (600.0, -3800.0, -0.3), (4200.0, -1500.0, 1.5), (2600.0, -700.0, 0.4),
            (1900.0, 2700.0, 0.9), (400.0, 2400.0, -0.5), (-600.0, 4200.0, 0.1), (-4200.0, 1200.0, 1.2), (-1500.0, 2200.0, -0.9), (4200.0, 4100.0, 0.7)].into_iter().enumerate() {
            let c = vec2(x, y);
            let dir = Vec2::from_angle(a);
            let n = vec2(-dir.y, dir.x);
            let pts: Vec<(f32, f32)> = (-4..=4).map(|k| { let p = c + dir * (k as f32 * 110.0) + n * r.f(-55.0, 55.0); (p.x, p.y) }).collect();
            streets.push((spline(&pts), 6));
            m.poi.push((c, "деревня"));
            let _ = i;
        }
        for s in &streets { let (w, col) = if s.1 == 6 { (7.0, 0x8B6B45) } else { (10.0, 0x4A4D52) }; m.road(s.0.clone(), w, col); }
        // соединяем концы дорог с ближайшей другой дорогой
        let mut links: Vec<(Vec<Vec2>, f32, u32)> = Vec::new();
        for (ri, rd) in m.roads.iter().enumerate() {
            if rd.pts.len() < 2 || (rd.w > 20.0 && rd.pts[0].distance(*rd.pts.last().unwrap()) < 5.0) { continue; }
            let limit = if rd.col == 0x8B6B45 { 1300.0 } else { 450.0 };
            for e in [rd.pts[0], *rd.pts.last().unwrap()] {
                let (mut best, mut at) = (limit, None);
                for (rj, o) in m.roads.iter().enumerate() {
                    if rj == ri { continue; }
                    for sg in o.pts.windows(2) {
                        let d = sg[1] - sg[0];
                        let q = sg[0] + d * ((e - sg[0]).dot(d) / d.length_squared().max(0.01)).max(0.0).min(1.0);
                        if e.distance(q) < best { best = e.distance(q); at = Some(q); }
                    }
                }
                if let Some(q) = at {
                    if best > 4.0 {
                        let n = (q - e).normalize();
                        let mid = (e + q) * 0.5 + vec2(-n.y, n.x) * r.f(-0.15, 0.15) * best;
                        links.push((spline(&[(e.x, e.y), (mid.x, mid.y), (q.x, q.y)]), rd.w.min(12.0).max(7.0), rd.col));
                    }
                }
            }
        }
        for l in links { m.road(l.0, l.1, l.2); }
        // дома вдоль улиц: у каждого стиля свои размеры и цвета
        for (pts, style) in &streets {
            // шаг, отступ, ширина, глубина, высота
            let (step, off, w, d, h) = [(52.0, 24.0, 40.0, 16.0, 26.0), (46.0, 24.0, 34.0, 12.0, 15.0), (60.0, 34.0, 28.0, 18.0, 48.0),
                (24.0, 17.0, 10.0, 9.0, 5.0), (70.0, 38.0, 45.0, 28.0, 10.0), (34.0, 20.0, 22.0, 18.0, 20.0), (30.0, 18.0, 9.0, 8.0, 4.0)][*style];
            let cols = [[0xD8C08A, 0xC9A06A, 0xE0D2B0], [0xB9B4A8, 0xA85C48, 0xC9C9C4], [0xAFC0CF, 0xE3E0DA, 0x8FA0B0], [0x8A5A32, 0x6E8B5A, 0x9A7B55],
                [0x8C8078, 0x6F7378, 0x9B5B45], [0xD9CBB0, 0xB0705A, 0x9FAE9A], [0x8A5A32, 0x5F7E8C, 0x7A6A4A]][*style];
            let mut carry = 10.0;
            for s in pts.windows(2) {
                let t = (s[1] - s[0]).normalize();
                let len = s[0].distance(s[1]);
                while carry < len {
                    for side in [1.0f32, -1.0] {
                        let p = s[0] + t * carry + vec2(-t.y, t.x) * side * (off + r.f(-3.0, 7.0));
                        let k = r.f(0.65, 1.25);
                        let b = Bld { p, ang: t.y.atan2(t.x) + r.f(-0.12, 0.12), w: w * k, d: d * r.f(0.85, 1.2), h: h * r.f(0.8, 1.25),
                            col: cols[r.f(0.0, 2.99) as usize], roof: *style == 3 || *style == 6 };
                        if m.place(b) && *style == 6 {
                            // забор перед домом
                            let f = p - vec2(-t.y, t.x) * side * 8.0;
                            m.blds.entry(cell(f, 96.0)).or_default().push(Bld { p: f, w: 16.0, d: 0.4, h: 1.2, col: 0x6B4A2B, roof: false, ..b });
                        }
                    }
                    carry += step * r.f(0.8, 1.4);
                }
                carry -= len;
            }
        }
        // службы: переделываем случайные дома в каждом районе
        let kinds: [(&str, u32); 8] = [("Больница", 0xF4F4F4), ("Полиция", 0x2F55B0), ("МЧС", 0xD03A2A), ("Ларёк", 0x2FAE8E),
            ("Метро", 0xE02020), ("АЗС", 0xF0C020), ("Парковка", 0x55585E), ("Церковь", 0xE8C860)];
        let spots: Vec<Vec2> = m.dist.iter().map(|d| d.c).chain(m.poi.iter().map(|p| p.0)).collect();
        for (n, c) in spots.iter().enumerate() {
            let k = if n >= m.dist.len() { 7 } else { n % 7 };
            let k = if k == 4 && n >= 10 { 3 } else { k };
            let best = m.blds.values_mut().flatten().filter(|b| b.d > 1.0 && b.p.distance(*c) < 350.0)
                .min_by(|a, b| a.p.distance(*c).partial_cmp(&b.p.distance(*c)).unwrap());
            if let Some(b) = best {
                b.col = kinds[k].1;
                if k == 6 { b.h = 0.3; }
                if k == 7 { b.h = 16.0; b.roof = true; }
                m.poi.push((b.p, kinds[k].0));
            }
        }
        // остановки вдоль трасс
        let stops: Vec<Vec2> = m.roads.iter().filter(|x| x.w > 20.0).flat_map(|x| x.pts.windows(2).step_by(18).map(|s| {
            let t = (s[1] - s[0]).normalize(); s[0] + vec2(-t.y, t.x) * 17.0 })).collect();
        for p in stops { m.place(Bld { p, ang: 0.0, w: 6.0, d: 3.0, h: 3.0, col: 0x3AA0D8, roof: false }); }
        // Кремль: неровная стена, башни, вытянутая площадь, собор
        let wall = [vec2(-330.0, -90.0), vec2(-70.0, -170.0), vec2(-35.0, 130.0), vec2(-190.0, 190.0), vec2(-330.0, -90.0)];
        for s in wall.windows(2) {
            let (c, t) = ((s[0] + s[1]) * 0.5, s[1] - s[0]);
            let part = Bld { p: c, ang: t.y.atan2(t.x), w: t.length(), d: 6.0, h: 12.0, col: 0x9C3D30, roof: false };
            m.blds.entry(cell(c, 96.0)).or_default().push(part);
            m.blds.entry(cell(s[0], 96.0)).or_default().push(Bld { p: s[0], w: 15.0, d: 15.0, h: 34.0, roof: true, ..part });
        }
        for (x, y, w, h, col) in [(5.0, 135.0, 13.0, 32.0, 0xA8483A), (-9.0, 130.0, 9.0, 21.0, 0x2E7D5B), (19.0, 138.0, 9.0, 23.0, 0x2F5FB0), (7.0, 149.0, 9.0, 18.0, 0xC99A2E), (-200.0, 20.0, 40.0, 20.0, 0xE8D8A0)] {
            m.blds.entry(cell(vec2(x, y), 96.0)).or_default().push(Bld { p: vec2(x, y), ang: 0.2, w, d: w, h, col, roof: true });
        }
        m.road(spline(&[(-10.0, -250.0), (8.0, -90.0), (22.0, 60.0), (30.0, 190.0)]), 46.0, 0x6E5F5C);
        m.road(spline(&[(-850.0, 540.0), (-280.0, 190.0), (120.0, 260.0), (560.0, 350.0)]), 12.0, 0x4A4D52);
        m.poi.push((vec2(10.0, -30.0), "Красная площадь"));

        // Final geometry validation: manually inserted landmarks and fences
        // must obey the same road-clearance rule as procedurally placed houses.
        let road_segments = &m.segs;
        for buildings in m.blds.values_mut() {
            buildings.retain(|b| {
                let footprint = b.w.max(b.d) * 0.55;
                Map::near(road_segments, b.p) >= footprint + 7.0
            });
        }
        m.blds.retain(|_, v| !v.is_empty());
        m
    }
}

pub(crate) fn rgb(c: u32, k: f32) -> Color {
    // Мягкая цветокоррекция игрового мира: немного больше насыщенности и
    // яркости, без простого пересвета всех каналов до белого.
    let r = ((c >> 16) & 255) as f32 / 255.0;
    let g = ((c >> 8) & 255) as f32 / 255.0;
    let b = (c & 255) as f32 / 255.0;
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let sat = 1.18;
    let lift = 1.035;
    Color::new(
        (luma + (r - luma) * sat) * k * lift,
        (luma + (g - luma) * sat) * k * lift,
        (luma + (b - luma) * sat) * k * lift,
        1.0,
    )
}
#[derive(Default)]
struct Builder { done: Vec<Mesh>, v: Vec<Vertex>, i: Vec<u16> }
impl Builder {
    fn quad(&mut self, p: [Vec3; 4], c: [Color; 4]) {
        if self.i.len() >= 3600 { self.flush(); }
        let n = self.v.len() as u16;
        for k in 0..4 { self.v.push(Vertex::new2(p[k] * K, Vec2::ZERO, c[k])); }
        self.i.extend_from_slice(&[n, n + 1, n + 2, n, n + 2, n + 3]);
    }
    fn flush(&mut self) {
        if !self.v.is_empty() { self.done.push(Mesh { vertices: std::mem::take(&mut self.v), indices: std::mem::take(&mut self.i), texture: None }); }
    }
    // повёрнутая коробка; top < 1 сужает верх
    fn boxy(&mut self, c: Vec3, ang: f32, w: f32, h: f32, d: f32, col: u32, top: f32) {
        let a = Vec2::from_angle(ang);
        let p = |x: f32, z: f32, up: f32| {
            let q = a.rotate(vec2(x * w, z * d) * 0.5 * (1.0 + (top - 1.0) * up));
            c + vec3(q.x, h * up, q.y)
        };
        for (x, z, u, v, l) in [(-1.0, -1.0, 1.0, -1.0, 0.8), (1.0, -1.0, 1.0, 1.0, 0.65), (1.0, 1.0, -1.0, 1.0, 0.95), (-1.0, 1.0, -1.0, -1.0, 0.72)] {
            self.quad([p(x, z, 0.0), p(u, v, 0.0), p(u, v, 1.0), p(x, z, 1.0)], [rgb(col, l); 4]);
        }
        self.quad([p(-1.0, -1.0, 1.0), p(1.0, -1.0, 1.0), p(1.0, 1.0, 1.0), p(-1.0, 1.0, 1.0)], [rgb(col, 1.1); 4]);
    }
}

fn terrain_mesh_y(m: &Map, p: Vec2) -> f32 {
    // Match the exact 8 m terrain grid and its q0-q2 triangle diagonal.
    // Road vertices sampled from the raw height function caused visible gaps
    // because they did not match the triangulated ground mesh.
    let step = CH / 24.0;
    let ix = (p.x / step).floor();
    let iz = (p.y / step).floor();
    let x0 = ix * step;
    let z0 = iz * step;
    let fx = ((p.x - x0) / step).clamp(0.0, 1.0);
    let fz = ((p.y - z0) / step).clamp(0.0, 1.0);
    let h = |x: f32, z: f32| {
        let q = vec2(x, z);
        if m.water_dist(q) < 0.0 { -1.5 } else { m.height(q) - carve(m, q) }
    };
    let h00 = h(x0, z0);
    let h10 = h(x0 + step, z0);
    let h11 = h(x0 + step, z0 + step);
    let h01 = h(x0, z0 + step);
    if fx >= fz {
        h00 + fx * (h10 - h00) + fz * (h11 - h10)
    } else {
        h00 + fz * (h01 - h00) + fx * (h11 - h01)
    }
}
fn road_y(m: &Map, p: Vec2) -> f32 {
    let water = m.water_dist(p);
    if water < 0.0 {
        // Elevated deck over rivers and lakes.
        m.height(p) + 3.6
    } else {
        let lift = 3.5 * ((40.0 - water) / 30.0).max(0.0).min(1.0);
        terrain_mesh_y(m, p) + 0.12 + lift
    }
}
fn carve(m: &Map, p: Vec2) -> f32 {
    // Only a shallow shoulder recess: deep carving made roads look suspended
    // above the terrain sampled by the coarse ground mesh.
    0.18 * ((10.0 - Map::near(&m.segs, p)) / 10.0).max(0.0).min(1.0)
}

fn build(m: &Map, k: (i32, i32), st: &Settings) -> Vec<Mesh> {
    let o = vec2(k.0 as f32, k.1 as f32) * CH;
    let mut b = Builder::default();
    const N: usize = 24;
    let g: Vec<(Vec3, Color)> = (0..(N + 1) * (N + 1)).map(|i| {
        let p = o + vec2((i % (N + 1)) as f32, (i / (N + 1)) as f32) * (CH / N as f32);
        let y = if m.water_dist(p) < 0.0 { -1.5 } else { m.height(p) - carve(m, p) };
        let coarse = noise(p, if st.texture == 0 { 34.0 } else { 18.0 });
        let fine = if st.texture >= 1 {
            noise(p, 3.8) * 0.085 + noise(p, 9.0) * 0.055
                + if st.texture >= 2 { noise(p, 1.7) * 0.035 } else { 0.0 }
        } else { 0.0 };
        let slope_x = m.height(p + vec2(8.0, 0.0)) - m.height(p - vec2(8.0, 0.0));
        let slope_z = m.height(p + vec2(0.0, 8.0)) - m.height(p - vec2(0.0, 8.0));
        // Per-vertex directional + hemispheric lighting. Unlike the old
        // height-gradient multiplier this uses a normalized surface normal,
        // so hills and road shoulders receive coherent light and shade.
        let normal = vec3(-slope_x / 16.0, 1.0, -slope_z / 16.0).normalize_or_zero();
        let sun_dir = vec3(-0.42, 0.82, 0.38).normalize();
        let diffuse = normal.dot(sun_dir).max(0.0);
        let sky_fill = (normal.y * 0.5 + 0.5).clamp(0.0, 1.0);
        let directional = match st.lighting {
            0 => 0.98,
            1 => 0.56 + diffuse * 0.34 + sky_fill * 0.10,
            _ => 0.48 + diffuse * 0.42 + sky_fill * 0.16,
        };
        let detail = (directional + (coarse - 0.5) * 0.12 + fine).clamp(0.58, 1.24);
        (vec3(p.x, y, p.y), rgb(m.color(p), detail))
    }).collect();
    for z in 0..N { for x in 0..N {
        let i = z * (N + 1) + x;
        let q = [g[i], g[i + 1], g[i + N + 2], g[i + N + 1]];
        b.quad([q[0].0, q[1].0, q[2].0, q[3].0], [q[0].1, q[1].1, q[2].1, q[3].1]);
    } }
    // Дороги клипуются по границам чанка, а каждая кромка получает
    // собственную высоту рельефа. Это убирает пропуски на границах чанков
    // и пересечения дорожного полотна с землёй на склонах.
    let chunk_rect = Rect::new(o.x, o.y, CH, CH);
    for road in &m.roads {
        for seg in road.pts.windows(2) {
            let (p0, p1) = match clip_segment_rect(seg[0], seg[1], chunk_rect) {
                Some(v) => v,
                None => continue,
            };
            let delta = p1 - p0;
            if delta.length_squared() < 0.01 { continue; }
            let t = delta.normalize();
            let n = vec2(-t.y, t.x) * road.w * 0.5;
            let at = |p: Vec2| vec3(p.x, road_y(m, p) + 0.08, p.y);
            let road_tone = |p: Vec2| {
                let grain = if st.texture == 0 { 0.0 } else {
                    (noise(p, 2.4) - 0.5) * 0.18 + (noise(p, 11.0) - 0.5) * 0.12
                        + if st.texture >= 2 { (noise(p, 0.9) - 0.5) * 0.06 } else { 0.0 }
                };
                rgb(road.col, (1.0 + grain).clamp(0.78, 1.18))
            };
            b.quad([at(p0 + n), at(p1 + n), at(p1 - n), at(p0 - n)],
                [road_tone(p0 + n), road_tone(p1 + n), road_tone(p1 - n), road_tone(p0 - n)]);

            if road.w >= 20.0 {
                let mark = vec2(-t.y, t.x) * 0.22;
                let len = p0.distance(p1);
                if len > 8.0 {
                    let a = p0 + t * (len * 0.2);
                    let z = p0 + t * (len * 0.48);
                    b.quad([at(a + mark) + vec3(0.0, 0.18, 0.0), at(z + mark) + vec3(0.0, 0.18, 0.0),
                            at(z - mark) + vec3(0.0, 0.18, 0.0), at(a - mark) + vec3(0.0, 0.18, 0.0)], [rgb(0xE9E7D9, 0.88); 4]);
                }
            }
            if road.w > 20.0 && road.w < 30.0 {
                let e = vec2(-t.y, t.x) * 0.3;
                let mid = (p0 + p1) * 0.5;
                b.quad([at(p0 + e) + vec3(0.0, 0.22, 0.0), at(mid + e) + vec3(0.0, 0.22, 0.0),
                        at(mid - e) + vec3(0.0, 0.22, 0.0), at(p0 - e) + vec3(0.0, 0.22, 0.0)], [rgb(0xE8E8E8, 1.0); 4]);
            }
            if m.water_dist((p0 + p1) * 0.5) < 0.0 {
                let mid = (p0 + p1) * 0.5;
                for side in [n, -n] {
                    b.boxy(at(mid + side) + vec3(0.0, -6.0, 0.0), t.y.atan2(t.x), 2.0, 7.5, 1.0, 0xB0B0B0, 1.0);
                }
            }
        }
    }
    for i in k.0 * 2..k.0 * 2 + 2 { for j in k.1 * 2..k.1 * 2 + 2 {
        if let Some(v) = m.blds.get(&(i, j)) {
            for h in v {
                let c = vec3(h.p.x, m.height(h.p), h.p.y);
                b.boxy(c, h.ang, h.w, h.h, h.d, h.col, 1.0);
                // Architectural detailing: illuminated window grids, facade bands and roof caps.
                if st.texture > 0 && h.h > 7.0 && h.w > 10.0 && h.d > 7.0 {
                    let a = Vec2::from_angle(h.ang);
                    let facade = |x: f32, z: f32, y: f32| {
                        let q = a.rotate(vec2(x, z));
                        vec3(h.p.x + q.x, m.height(h.p) + y, h.p.y + q.y)
                    };
                    let rows = ((h.h / if st.texture == 2 { 3.8 } else { 5.0 }).floor() as i32).max(1).min(12);
                    let cols = ((h.w / if st.texture == 2 { 3.4 } else { 4.5 }).floor() as i32).max(2).min(10);
                    let pane = if hash(h.p.x as i32, h.p.y as i32) > 0.48 { 0x91B9D2 } else { 0xE5C98B };
                    for side in [-1.0f32, 1.0] {
                        for row in 0..rows {
                            for col in 0..cols {
                                let x = -h.w * 0.5 + (col as f32 + 0.5) * h.w / cols as f32;
                                let y = 2.2 + (row as f32 + 0.5) * (h.h - 3.0) / rows as f32;
                                let z = side * (h.d * 0.5 + 0.035);
                                let q = [facade(x - 0.65, z, y - 0.9), facade(x + 0.65, z, y - 0.9),
                                         facade(x + 0.65, z, y + 0.9), facade(x - 0.65, z, y + 0.9)];
                                let glow = if hash(col + row * 17, h.p.x as i32 + h.p.y as i32) > 0.43 { 1.0 } else { 0.42 };
                                b.quad(q, [rgb(pane, glow); 4]);
                            }
                        }
                    }
                    // Subtle horizontal concrete bands give larger buildings a more believable scale.
                    for f in [0.02, 0.98] {
                        let y = h.h * f;
                        let z = h.d * 0.5 + 0.06;
                        b.quad([facade(-h.w * 0.5, z, y), facade(h.w * 0.5, z, y),
                                facade(h.w * 0.5, z + 0.08, y + 0.18), facade(-h.w * 0.5, z + 0.08, y + 0.18)], [rgb(0xD5DCE4, 0.62); 4]);
                    }
                }
                if h.roof {
                    b.boxy(c + vec3(0.0, h.h, 0.0), h.ang, h.w * 1.1, if h.h > 20.0 && h.w > 12.0 { 1.2 } else { 0.6 }, h.d * 1.1, 0x596574, 0.92);
                } else if h.h > 8.0 && h.d > 8.0 {
                    for f in [0.3, 0.65] { b.boxy(c + vec3(0.0, h.h * f, 0.0), h.ang, h.w + 0.3, 1.6, h.d + 0.3, 0x33414F, 1.0); }
                }
            }
        }
    } }
    // деревья со случайным смещением
    let mut r = Rng((hash(k.0, k.1) * 1e7) as u32);
    for _ in 0..220 {
        let p = o + vec2(r.f(0.0, CH), r.f(0.0, CH));
        let town = m.dist.iter().any(|d| d.inside(p));
        if (!m.forest(p) && r.f(0.0, 1.0) > 0.07) || (town && r.f(0.0, 1.0) > 0.15) || m.water_dist(p) < 6.0 || Map::near(&m.segs, p) < 6.0 { continue; }
        let c = vec3(p.x, m.height(p), p.y);
        let s = r.f(0.6, 1.4);
        if p.y + (noise(p, 1100.0) - 0.5) * 2600.0 < -900.0 || r.f(0.0, 1.0) > 0.6 {
            // Layered conifer silhouette instead of a single low-poly spike.
            let a = r.f(0.0, 3.0);
            b.boxy(c, a, 0.8 * s, 4.0 * s, 0.8 * s, 0x66513A, 1.0);
            for layer in 0..4 {
                let f = layer as f32;
                let palette = [0x1D472D, 0x285B35, 0x367044, 0x4A8050];
                let width = (7.8 - f * 1.45) * s;
                b.boxy(c + vec3(0.0, (2.8 + f * 2.35) * s, 0.0), a,
                    width, (6.2 - f * 0.35) * s, width,
                    palette[layer], 0.12 + f * 0.04);
            }
        } else {
            b.boxy(c, 0.0, 0.9 * s, 5.5 * s, 0.9 * s, 0x76553A, 1.0);
            let leaf = if p.y > 2200.0 { 0xC9962C } else { 0x477D45 };
            b.boxy(c + vec3(0.0, 4.0 * s, 0.0), r.f(0.0, 3.0), 5.8 * s, 4.8 * s, 5.8 * s, leaf, 0.48);
            b.boxy(c + vec3(-1.4 * s, 5.5 * s, 0.7 * s), r.f(0.0, 3.0), 3.8 * s, 3.5 * s, 4.0 * s, leaf, 0.55);
            b.boxy(c + vec3(1.3 * s, 5.1 * s, -0.8 * s), r.f(0.0, 3.0), 3.6 * s, 3.7 * s, 3.8 * s, leaf, 0.55);
        }
    }
    // Grass tufts are generated deterministically per chunk and excluded from
    // roads, water and building footprints. They are lightweight crossed quads.
    let grass_count = [0usize, 120, 220][st.grass.min(2)];
    for _ in 0..grass_count {
        let p = o + vec2(r.f(0.0, CH), r.f(0.0, CH));
        if m.water_dist(p) < 12.0 || Map::near(&m.segs, p) < 8.0 { continue; }
        if m.dist.iter().any(|d| d.inside(p)) && r.f(0.0, 1.0) > 0.22 { continue; }
        let (bi, bj) = cell(p, 96.0);
        let blocked = (-1..=1).any(|x| (-1..=1).any(|z| {
            m.blds.get(&(bi + x, bj + z)).map_or(false, |v| v.iter().any(|h| h.p.distance(p) < h.w.max(h.d) * 0.55 + 2.0))
        }));
        if blocked { continue; }
        let base_y = terrain_mesh_y(m, p) + 0.05;
        let h = r.f(0.28, if st.grass == 2 { 1.15 } else { 0.78 });
        let width = r.f(0.13, 0.29);
        let green = [0x477D39, 0x5E9140, 0x79A34A, 0x91A94F, 0x3C7138][(r.f(0.0, 4.99)) as usize];
        let mut blade = |a: f32| {
            let d = Vec2::from_angle(a) * width;
            let tip = Vec2::from_angle(a + 0.55) * (width * 0.35);
            let q = [vec3(p.x - d.x, base_y, p.y - d.y),
                     vec3(p.x + d.x, base_y, p.y + d.y),
                     vec3(p.x + tip.x, base_y + h, p.y + tip.y),
                     vec3(p.x - tip.x, base_y + h * 0.92, p.y - tip.y)];
            b.quad(q, [rgb(green, 0.75), rgb(green, 0.9), rgb(green, 1.18), rgb(green, 1.05)]);
        };
        blade(r.f(0.0, 3.14));
        blade(r.f(0.0, 3.14));
    }
    b.flush();
    b.done
}

// центры клеток 6 м, лежащих в воде (для анимированной поверхности)
fn water_cells(m: &Map, k: (i32, i32)) -> Vec<Vec2> {
    let o = vec2(k.0 as f32, k.1 as f32) * CH;
    let mut v = Vec::new();
    for i in 0..32 { for j in 0..32 {
        let p = o + vec2(i as f32 + 0.5, j as f32 + 0.5) * 6.0;
        if m.water_dist(p) < 0.0 { v.push(p); }
    } }
    v
}

pub struct World {
    car: CarModel, post: Option<Material>, spin: f32, steer: f32, cam_yaw: f32, cam_pitch: f32, cam_t: f32, drag: Option<(u64, Vec2)>, rt: Option<(RenderTarget, (u32, u32))>, waters: HashMap<(i32, i32), Vec<Vec2>>, puffs: Vec<(Vec3, Vec3, f32)>, puff_t: f32, swipe: Option<(u64, Vec2)>,
    m: Map, chunks: HashMap<(i32, i32), Vec<Mesh>>, pos: Vec2, angle: f32, speed: f32,
    pitch: f32, roll: f32, steer_angle: f32,
    tex: Option<Texture2D>, open: bool, center: Vec2, zoom: f32, fingers: Vec<(u64, Vec2)>,
    route: Option<Vec<Vec2>>, destination: Option<Vec2>, build_quality: (usize, usize, usize),
}

// Обрезает отрезок по прямоугольнику: линии карты не выходят за рамку мини-карты.
fn clip_map_line(a: Vec2, b: Vec2, r: Rect) -> Option<(Vec2, Vec2)> {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-d.x, a.x - r.x), (d.x, r.x + r.w - a.x),
        (-d.y, a.y - r.y), (d.y, r.y + r.h - a.y),
    ] {
        if p.abs() < 1e-6 {
            if q < 0.0 { return None; }
        } else {
            let t = q / p;
            if p < 0.0 { t0 = t0.max(t); } else { t1 = t1.min(t); }
            if t0 > t1 { return None; }
        }
    }
    Some((a + d * t0, a + d * t1))
}

impl World {
    pub fn new() -> Self {
        World { car: CarModel::load(0x2B4C7E), post: load_material(
            ShaderSource::Glsl { vertex: POST_VERTEX, fragment: POST_FRAGMENT },
            MaterialParams { uniforms: vec![
                UniformDesc::new("Grade", UniformType::Float4),
                UniformDesc::new("TexelSize", UniformType::Float2),
                UniformDesc::new("Sharpness", UniformType::Float1),
            ], ..Default::default() },
        ).ok(), spin: 0.0, steer: 0.0, cam_yaw: 0.0, cam_pitch: 0.38, cam_t: 0.0, drag: None, rt: None, waters: HashMap::new(), puffs: Vec::new(), puff_t: 0.0, swipe: None, m: Map::new(), chunks: HashMap::new(), pos: vec2(8.0, -90.0), angle: 3.1416, speed: 0.0, pitch: 0.0, roll: 0.0, steer_angle: 0.0,
            tex: None, open: false, center: Vec2::ZERO, zoom: 0.1, fingers: Vec::new(),
            route: None, destination: None, build_quality: (usize::MAX, usize::MAX, usize::MAX) }
    }
    pub fn load(&mut self, n: usize, st: &Settings) -> f32 {
        let quality = (st.texture, st.lighting, st.grass);
        if self.build_quality != quality {
            self.chunks.clear();
            self.waters.clear();
            self.build_quality = quality;
        }
        let rad = [2, 3, 4][st.dist.min(2)];
        let (px, pz) = cell(self.pos, CH);
        self.chunks.retain(|k, _| (k.0 - px).abs() <= rad + 1 && (k.1 - pz).abs() <= rad + 1);
        self.waters.retain(|k, _| (k.0 - px).abs() <= rad + 1 && (k.1 - pz).abs() <= rad + 1);
        let (mut left, mut ready) = (n, 0);
        for d in 0..=rad { for x in -d..=d { for z in -d..=d {
            if x.abs().max(z.abs()) != d { continue; }
            let k = (px + x, pz + z);
            if !self.chunks.contains_key(&k) && left > 0 { let c = build(&self.m, k, st); self.chunks.insert(k, c); let wc = water_cells(&self.m, k); self.waters.insert(k, wc); left -= 1; }
            if self.chunks.contains_key(&k) { ready += 1; }
        } } }
        ready as f32 / ((2 * rad + 1) * (2 * rad + 1)) as f32
    }
    fn map_image(&self) -> Texture2D {
        const N: u32 = 1024;
        let mut img = Image::gen_image_color(N as u16, N as u16, BLACK);
        let s = 2.0 * HALF / N as f32;
        for y in 0..N { for x in 0..N {
            let p = vec2(x as f32 * s - HALF, y as f32 * s - HALF);
            let shade = 1.0 + (self.m.height(p) - self.m.height(p + vec2(25.0, 25.0))) * 0.04;
            img.set_pixel(x, y, rgb(self.m.color(p), shade.max(0.7).min(1.3)));
        } }
        let tex = Texture2D::from_image(&img);
        tex.set_filter(FilterMode::Linear);
        tex
    }
    // дороги и здания поверх картинки карты
    fn draw_plan(&self, at: &dyn Fn(Vec2) -> Vec2, z: f32, view: (Vec2, Vec2), clip: Option<Rect>) {
        let seen = |p: Vec2| p.cmpge(view.0 - 100.0).all() && p.cmple(view.1 + 100.0).all();
        for road in &self.m.roads {
            if z < 0.08 && road.w < 15.0 { continue; }
            for s in road.pts.windows(2) {
                // Проверяем весь отрезок, а не только его начало: иначе
                // дорога пропадает на мини-карте, если сегмент входит в окно.
                let lo = s[0].min(s[1]) - Vec2::splat(road.w + 100.0);
                let hi = s[0].max(s[1]) + Vec2::splat(road.w + 100.0);
                if hi.cmplt(view.0).any() || lo.cmpgt(view.1).any() { continue; }
                let (a, b) = (at(s[0]), at(s[1]));
                let line = if let Some(r) = clip { clip_map_line(a, b, r) } else { Some((a, b)) };
                if let Some((a, b)) = line {
                    draw_line(a.x, a.y, b.x, b.y, (road.w * z).max(1.5),
                        rgb(if road.w > 20.0 { 0xF0C860 } else if road.col == 0x8B6B45 { 0xA98458 } else { 0xE6E6E6 }, 1.0));
                }
            }
        }
        if z < 0.2 { return; }
        for h in self.m.blds.values().flatten().filter(|h| seen(h.p)) {
            let a = Vec2::from_angle(h.ang);
            let c = |x: f32, y: f32| at(h.p + a.rotate(vec2(x * h.w, y * h.d) * 0.5));
            let q = [c(-1.0, -1.0), c(1.0, -1.0), c(1.0, 1.0), c(-1.0, 1.0)];
            draw_triangle(q[0], q[1], q[2], rgb(h.col, 0.9));
            draw_triangle(q[0], q[2], q[3], rgb(h.col, 0.9));
        }
    }
    pub fn frame(&mut self, font: &Font, st: &Settings) -> Ev {
        self.load(1, st);
        let (sw, sh) = (screen_width(), screen_height());
        if self.tex.is_none() { self.tex = Some(self.map_image()); }
        if self.open { return self.full_map(font); }
        let u = sh * 0.2;
        let dt = get_frame_time().min(0.05);
        let ts = touches();
        let held = |r: Rect| ts.iter().any(|t| r.contains(t.position));
        let n = u * 1.4;
        let o = vec2(sw - n - 20.0, 20.0);
        let (mini, exit) = (Rect::new(o.x, o.y, n, n), Rect::new(20.0, 20.0, u * 1.2, u * 0.5));
        let (pad_l, pad_r) = (Rect::new(u * 0.3, sh - u * 1.3, u, u), Rect::new(u * 1.5, sh - u * 1.3, u, u));
        let (gas, brk) = (Rect::new(sw - u * 1.3, sh - u * 1.3, u, u), Rect::new(sw - u * 2.5, sh - u * 1.3, u, u));
        let stick = vec2(u * 1.4, sh - u * 1.4);
        let sz = Rect::new(stick.x - u * 1.1, stick.y - u * 1.1, u * 2.2, u * 2.2);
        let low = Rect::new(0.0, sh * 0.5, sw, sh * 0.5);
        // зоны, которые не крутят камеру
        let mut zones = vec![mini, exit];
        match st.ctrl { 1 => zones.extend_from_slice(&[pad_l, pad_r, gas, brk]), 0 => zones.extend_from_slice(&[sz, gas, brk]), 2 => zones.push(low), _ => zones.push(sz) }

        // управление
        let (mut turn, mut gas_on, mut brake_on) = (0.0f32, false, false);
        let mut knob = Vec2::ZERO;
        match st.ctrl {
            1 => { turn = held(pad_l) as i32 as f32 - held(pad_r) as i32 as f32; gas_on = held(gas); brake_on = held(brk); }
            0 => {
                gas_on = held(gas); brake_on = held(brk);
                if let Some(t) = ts.iter().find(|t| sz.contains(t.position)) { knob = (t.position - stick) / (u * 0.9); turn = -knob.x.max(-1.0).min(1.0); }
            }
            3 => {
                if let Some(t) = ts.iter().find(|t| sz.contains(t.position)) {
                    knob = (t.position - stick) / (u * 0.9);
                    turn = -knob.x.max(-1.0).min(1.0); gas_on = knob.y < -0.3; brake_on = knob.y > 0.3;
                }
            }
            _ => {
                match ts.iter().find(|t| low.contains(t.position) && !mini.contains(t.position)) {
                    Some(t) => match self.swipe {
                        Some((id, start)) if id == t.id => {
                            let d = t.position - start;
                            turn = -(d.x / (sw * 0.12)).max(-1.0).min(1.0); gas_on = d.y < -sh * 0.04; brake_on = d.y > sh * 0.04;
                        }
                        _ => self.swipe = Some((t.id, t.position)),
                    },
                    None => self.swipe = None,
                }
            }
        }
        // камера: палец по свободной части экрана крутит её вокруг машины
        let pitch0 = [0.3f32, 0.38, 0.52][st.cam_h.min(2)];
        let mut moved = false;
        for t in ts.iter().filter(|t| !zones.iter().any(|z| z.contains(t.position))) {
            match (t.phase, self.drag) {
                (TouchPhase::Started, _) => self.drag = Some((t.id, t.position)),
                (TouchPhase::Moved, Some((id, last))) if id == t.id => {
                    let d = t.position - last;
                    self.cam_yaw -= d.x * 0.006;
                    self.cam_pitch = (self.cam_pitch + d.y * 0.004).max(0.05).min(1.3);
                    self.drag = Some((id, t.position));
                    moved = true;
                }
                _ => {}
            }
        }
        if !ts.iter().any(|t| Some(t.id) == self.drag.map(|d| d.0) && !matches!(t.phase, TouchPhase::Ended | TouchPhase::Cancelled)) { self.drag = None; }
        if moved || self.drag.is_some() { self.cam_t = 0.0; }
        else if self.speed.abs() > 1.0 { self.cam_t += dt; } else { self.cam_t = 0.0; }
        if self.cam_t > 2.0 {
            let pi = std::f32::consts::PI;
            self.cam_yaw = (self.cam_yaw + pi).rem_euclid(2.0 * pi) - pi;
            let k = (dt * 4.0).min(1.0);
            self.cam_yaw -= self.cam_yaw * k;
            self.cam_pitch += (pitch0 - self.cam_pitch) * k;
        }
        // Физическая модель: продольная динамика, масса, сопротивление,
        // уклон дороги и ограничение сцепления шин.
        const MASS_KG: f32 = 1500.0;
        const ENGINE_FORCE_N: f32 = 9000.0;
        const BRAKE_FORCE_N: f32 = 12500.0;
        const WHEEL_BASE: f32 = 2.7;
        let dir = vec2(self.angle.sin(), self.angle.cos());
        let ground_h = |p: Vec2| {
            if Map::near(&self.m.segs, p) <= 0.5 { road_y(&self.m, p) } else { terrain_mesh_y(&self.m, p) }
        };
        let sample = 2.0;
        let slope = ((ground_h(self.pos + dir * sample) - ground_h(self.pos - dir * sample)) / (2.0 * sample)).atan();
        let engine_accel = ENGINE_FORCE_N / MASS_KG;
        let brake_accel = BRAKE_FORCE_N / MASS_KG;
        let mut accel = -9.81 * slope.sin();
        // Педаль газа: если машина едет назад, сначала плавно гасим задний ход.
        if gas_on {
            accel += if self.speed < -0.25 { brake_accel * 0.75 } else { engine_accel };
        }
        // Тормоз: замедление вперёд, а после остановки — движение задним ходом.
        if brake_on {
            if self.speed > 0.35 {
                accel -= brake_accel;
            } else {
                accel -= 2.2;
            }
        }
        // Сопротивления направлены против текущего движения.
        accel -= 0.010 * self.speed * self.speed.abs() / MASS_KG * 100.0;
        if self.speed.abs() > 0.08 { accel -= 0.12 * self.speed.signum(); }
        self.speed = (self.speed + accel * dt).clamp(-5.5, 38.0);
        if !gas_on && !brake_on && self.speed.abs() < 0.12 { self.speed = 0.0; }

        // Прогрессивное рулевое управление: меньше угол колёс на скорости,
        // мягкое нарастание и ограничение угловой скорости кузова.
        let speed_k = (1.0 - self.speed.abs() / 42.0).clamp(0.0, 1.0);
        let max_steer = 0.105 + 0.085 * speed_k;
        let steer_target = turn * max_steer;
        self.steer_angle += (steer_target - self.steer_angle) * (dt * 4.5).min(1.0);
        let grip = if Map::near(&self.m.segs, self.pos) < 1.0 { 0.92 } else { 0.52 };
        let yaw_rate = (self.speed / WHEEL_BASE * self.steer_angle.tan() * grip * 0.58).clamp(-0.75, 0.75);
        self.angle += yaw_rate * dt;
        self.spin += self.speed * dt / (0.31 * CAR_SCALE);
        self.steer += (turn * 0.22 - self.steer) * (dt * 4.5).min(1.0);
        let dir = vec2(self.angle.sin(), self.angle.cos());
        let next = self.pos + dir * self.speed * dt;
        let (i, j) = cell(next, 96.0);
        let hit = (i - 1..=i + 1).any(|x| (j - 1..=j + 1).any(|y| self.m.blds.get(&(x, y)).map_or(false, |v| v.iter().any(|h| {
            let q = Vec2::from_angle(-h.ang).rotate(next - h.p);
            h.h > 1.0 && q.x.abs() < h.w / 2.0 + 1.8 && q.y.abs() < h.d / 2.0 + 1.8
        }))));
        let on_road = Map::near(&self.m.segs, next) < 1.0;
        if hit || (!on_road && self.m.water_dist(next) < 0.0) || next.x.abs() > HALF || next.y.abs() > HALF {
            self.speed *= -0.12;
        } else { self.pos = next; }

        // The 3D world is always rendered to an off-screen target so the
        // post-processing shader runs even at 100% resolution. The target has
        // a depth attachment; the old color-only target silently disabled
        // proper depth testing whenever resolution scaling was enabled.
        let scale = (st.res as f32 / 100.0).clamp(0.30, 1.0);
        let wh = (((sw * scale).round() as u32).max(1), ((sh * scale).round() as u32).max(1));
        if self.rt.as_ref().map_or(true, |r| r.1 != wh) {
            let t = render_target_ex(wh.0, wh.1, RenderTargetParams { sample_count: 1, depth: true });
            t.texture.set_filter(FilterMode::Linear);
            self.rt = Some((t, wh));
        }
        let rt = self.rt.as_ref().map(|r| r.0.clone());

        let y = if on_road { road_y(&self.m, self.pos) } else { terrain_mesh_y(&self.m, self.pos) };
        // Кузов повторяет продольный профиль склона: нос вверх на подъёме,
        // вниз на спуске. Сглаживание имитирует подвеску, без резких скачков.
        let pose_dir = vec2(self.angle.sin(), self.angle.cos());
        let front_h = ground_h(self.pos + pose_dir * (WHEEL_BASE * 0.5));
        let rear_h = ground_h(self.pos - pose_dir * (WHEEL_BASE * 0.5));
        let target_pitch = -((front_h - rear_h) / WHEEL_BASE).atan();
        let pitch_k = (dt * if self.speed.abs() > 1.0 { 7.0 } else { 4.0 }).min(1.0);
        self.pitch += (target_pitch - self.pitch) * pitch_k;
        let lateral_accel = self.speed * self.speed / WHEEL_BASE * self.steer_angle.tan();
        // Небольшой крен кузова вместо резкого заваливания на бок.
        let target_roll = (-lateral_accel / 9.81 * 0.010).clamp(-0.012, 0.012);
        self.roll += (target_roll - self.roll) * (dt * 3.0).min(1.0);
        let car = vec3(self.pos.x, y, self.pos.y);
        let ca = self.angle + self.cam_yaw;
        let dist = 10.5 + if st.cam_zoom { self.speed.abs() * 0.15 } else { 0.0 };
        let off = vec3(-ca.sin() * self.cam_pitch.cos(), self.cam_pitch.sin(), -ca.cos() * self.cam_pitch.cos()) * dist;
        let cp = car + off + vec3(0.0, 1.2, 0.0);
        let cy = cp.y.max(self.m.height(vec2(cp.x, cp.z)) + 1.0);
        set_camera(&Camera3D { position: vec3(cp.x, cy, cp.z) * K, target: (car + vec3(0.0, 1.5, 0.0)) * K, up: vec3(0.0, 1.0, 0.0), render_target: rt.clone(), ..Default::default() });
        let cycle = (get_time() as f32 * 0.018).sin() * 0.5 + 0.5;
        let sky = if st.sky == 0 {
            Color::new(0.18 + 0.48 * cycle, 0.25 + 0.45 * cycle, 0.42 + 0.38 * cycle, 1.0)
        } else {
            // Brighter saturated daytime sky with a cooler twilight floor.
            Color::new(0.16 + 0.30 * cycle, 0.40 + 0.45 * cycle, 0.72 + 0.27 * cycle, 1.0)
        };
        clear_background(sky);
        // Camera-centred sky dome: a real vertical colour gradient instead of
        // a single flat clear colour. The mesh follows the camera, so the
        // horizon stays filled while driving around the world.
        if st.sky > 0 {
            let mut dome = Builder::default();
            let radius = 900.0;
            let base = cp + vec3(0.0, -18.0, 0.0);
            let rings = 10usize;
            let slices = 40usize;
            for ring in 0..rings {
                let p0 = (ring as f32 / rings as f32) * std::f32::consts::FRAC_PI_2;
                let p1 = ((ring + 1) as f32 / rings as f32) * std::f32::consts::FRAC_PI_2;
                for slice in 0..slices {
                    let a0 = slice as f32 / slices as f32 * std::f32::consts::TAU;
                    let a1 = (slice + 1) as f32 / slices as f32 * std::f32::consts::TAU;
                    let point = |phi: f32, a: f32| {
                        base + vec3(a.cos() * phi.cos() * radius,
                                    phi.sin() * radius,
                                    a.sin() * phi.cos() * radius)
                    };
                    let horizon = Color::new(0.52, 0.76, 0.91, 1.0);
                    let zenith = if st.sky == 2 {
                        Color::new(0.10, 0.43, 0.78, 1.0)
                    } else {
                        Color::new(0.20, 0.57, 0.86, 1.0)
                    };
                    let blend = |v: f32| Color::new(
                        horizon.r + (zenith.r - horizon.r) * v,
                        horizon.g + (zenith.g - horizon.g) * v,
                        horizon.b + (zenith.b - horizon.b) * v, 1.0);
                    dome.quad(
                        [point(p0, a0), point(p0, a1), point(p1, a1), point(p1, a0)],
                        [blend(ring as f32 / rings as f32),
                         blend(ring as f32 / rings as f32),
                         blend((ring + 1) as f32 / rings as f32),
                         blend((ring + 1) as f32 / rings as f32)]
                    );
                }
            }
            dome.flush();
            for mesh in &dome.done { draw_mesh(mesh); }
        }
        // Puffy stylized cloud formations. Higher tiers add more lobes and
        // brighter upper surfaces; all clouds drift slowly across the sky.
        let cloud_count = [0usize, 7, 13][st.sky.min(2)];
        let cloud_t = get_time() as f32 * 0.22;
        for i in 0..cloud_count {
            let fi = i as f32;
            let dx = ((fi * 2.37 + cloud_t * 0.12).sin()) * 175.0;
            let dz = -210.0 + (fi * 1.71).cos() * 135.0;
            let center = vec3(cp.x + dx, cp.y + 88.0 + (fi * 0.8).sin() * 10.0, cp.z + dz);
            let cloud = Color::new(0.91, 0.96, 1.0, 0.96);
            draw_sphere((center + vec3(-17.0, -1.5, 0.0)) * K, 13.0 * K, None, cloud);
            draw_sphere((center + vec3(-7.0, 4.0, 0.0)) * K, 16.0 * K, None, Color::new(0.98, 0.99, 1.0, 0.98));
            draw_sphere(center * K, 18.0 * K, None, cloud);
            draw_sphere((center + vec3(15.0, -2.0, 1.0)) * K, 12.0 * K, None, cloud);
            if st.sky == 2 {
                draw_sphere((center + vec3(3.0, 8.0, 0.0)) * K, 11.0 * K, None, WHITE);
                draw_sphere((center + vec3(25.0, -4.0, 0.0)) * K, 8.0 * K, None, Color::new(0.82, 0.91, 1.0, 0.95));
            }
        }
        let look = vec2(-off.x, -off.z).normalize_or_zero();
        for (k, meshes) in &self.chunks {
            let mid = vec2(k.0 as f32 + 0.5, k.1 as f32 + 0.5) * CH;
            if (mid - vec2(cp.x, cp.z)).dot(look) < -CH { continue; }
            for mesh in meshes { draw_mesh(mesh); }
        }
        let tm = get_time() as f32;
        if st.water > 0 {
            let stride = [1i32, 4, 2, 1, 1][st.water];
            let wave = |x: f32, z: f32| if st.water >= 2 { (tm * 1.6 + x * 0.12).sin() * 0.18 + (tm * 1.1 + z * 0.17).cos() * 0.14 } else { 0.0 };
            let mut wb = Builder::default();
            for (k, cells) in &self.waters {
                let mid = vec2(k.0 as f32 + 0.5, k.1 as f32 + 0.5) * CH;
                if (mid - vec2(cp.x, cp.z)).dot(look) < -CH { continue; }
                for c in cells {
                    let (ix, iz) = ((c.x / 6.0).floor() as i32, (c.y / 6.0).floor() as i32);
                    if ix.rem_euclid(stride) != 0 || iz.rem_euclid(stride) != 0 { continue; }
                    let (sz, x0, z0) = (6.0 * stride as f32, ix as f32 * 6.0, iz as f32 * 6.0);
                    let sh = 0.5 + 0.5 * (tm * 1.2 + x0 * 0.03 + z0 * 0.04).sin();
                    let ripple = (tm * 1.8 + x0 * 0.045 + z0 * 0.032).sin().abs();
                    let mut col = Color::new(0.055 + 0.09 * sh, 0.19 + 0.16 * sh, 0.34 + 0.25 * sh, 0.94);
                    if ripple > 0.94 || (st.water == 4 && hash(ix, iz ^ (tm * 2.0) as i32) > 0.90) {
                        col = Color::new(0.62, 0.78, 0.91, 0.96);
                    }
                    let q = |x: f32, z: f32| vec3(x, -1.1 + wave(x, z), z);
                    wb.quad([q(x0, z0), q(x0 + sz, z0), q(x0 + sz, z0 + sz), q(x0, z0 + sz)], [col; 4]);
                }
            }
            wb.flush();
            for mesh in &wb.done { draw_mesh(mesh); }
        }
        let t = get_time() % 30.0;
        let col = if t < 12.0 { GREEN } else if t < 15.0 { YELLOW } else { RED };
        for l in self.m.lights.iter().filter(|l| l.distance(self.pos) < 250.0) {
            let p = *l + vec2(7.0, 7.0);
            let p = vec3(p.x, self.m.height(p), p.y);
            draw_cube((p + vec3(0.0, 2.4, 0.0)) * K, vec3(0.22, 4.8, 0.22) * K, None, Color::new(0.12, 0.14, 0.17, 1.0));
            draw_cube((p + vec3(0.0, 4.9, 0.0)) * K, vec3(0.95, 1.25, 0.8) * K, None, Color::new(0.07, 0.08, 0.1, 1.0));
            draw_sphere((p + vec3(0.0, 5.0, 0.42)) * K, 0.32 * K, None, col);
            draw_sphere((p + vec3(0.0, 5.0, 0.42)) * K, 0.52 * K, None, Color::new(col.r, col.g, col.b, 0.12));
        }
        if st.shadow >= 1 { self.car.draw_shadow(car, self.angle, K, CAR_SCALE, st.shadow); } else {
            // оптимизированная тень: тёмное пятно под машиной
            let rot = Vec2::from_angle(-self.angle);
            let shade = Color::new(0.0, 0.0, 0.0, 0.35);
            let mut v = vec![Vertex::new2(vec3(car.x, car.y + 0.1, car.z) * K, Vec2::ZERO, shade)];
            for a in 0..=16 {
                let (s, c) = ((a as f32 * 0.3927).sin(), (a as f32 * 0.3927).cos());
                let r = rot.rotate(vec2(c * 1.6, s * 3.3));
                v.push(Vertex::new2(vec3(car.x + r.x, car.y + 0.1, car.z + r.y) * K, Vec2::ZERO, shade));
            }
            let idx: Vec<u16> = (1..=16).flat_map(|a| [0, a as u16, a as u16 + 1]).collect();
            draw_mesh(&Mesh { vertices: v, indices: idx, texture: None });
        }
        self.car.draw(car, self.angle, self.spin, self.steer, self.pitch, self.roll, K, CAR_SCALE, if st.refl >= 1 { Some(vec3(cp.x, cy, cp.z)) } else { None }, st.ao, st.gi);
        // Задние стоп-сигналы: красный свет включается при торможении
        // и при включённом заднем ходе.
        let brake_lamps = brake_on || (self.speed < -0.15);
        let lamp_dir = vec2(self.angle.sin(), self.angle.cos());
        let lamp_side = vec2(lamp_dir.y, -lamp_dir.x);
        let lamp_back = self.pos - lamp_dir * 1.72;
        let lamp_y = y + 0.78;
        let lamp_color = if brake_lamps { Color::new(1.0, 0.015, 0.01, 1.0) } else { Color::new(0.28, 0.012, 0.012, 1.0) };
        for side in [-1.0f32, 1.0] {
            let lp = vec3(lamp_back.x + lamp_side.x * 0.62 * side, lamp_y, lamp_back.y + lamp_side.y * 0.62 * side);
            draw_cube(lp * K, vec3(0.24, 0.12, 0.08) * K, None, lamp_color);
            if brake_lamps {
                draw_sphere(lp * K, 0.10 * K, None, Color::new(1.0, 0.02, 0.01, 0.22));
            }
        }
        // эффекты: пыль из-под колёс, на высоком качестве ещё дождь
        let maxp = [0usize, 24, 60][st.fx.min(2)];
        self.puff_t += dt;
        if maxp > 0 && self.speed.abs() > 4.0 && self.puff_t > 0.05 && self.puffs.len() < maxp {
            self.puff_t = 0.0;
            let back = vec3(-dir.x, 0.0, -dir.y);
            let side = vec3(dir.y, 0.0, -dir.x) * macroquad::rand::gen_range(-1.0f32, 1.0) * 1.4;
            self.puffs.push((car + back * 2.9 + side + vec3(0.0, 0.3, 0.0), vec3(macroquad::rand::gen_range(-0.6f32, 0.6), 1.0, macroquad::rand::gen_range(-0.6f32, 0.6)), 0.0));
        }
        for p in self.puffs.iter_mut() { p.2 += dt; p.0 += p.1 * dt; }
        self.puffs.retain(|p| p.2 < 1.2);
        for p in &self.puffs {
            let a = 0.35 * (1.0 - p.2 / 1.2);
            draw_cube(p.0 * K, Vec3::splat(0.6 + p.2 * 1.6) * K, None, Color::new(0.72, 0.7, 0.64, a));
        }
        if st.fx >= 2 {
            for i in 0..140 {
                let x = cp.x + (hash(i, 1) - 0.5) * 80.0;
                let z = cp.z + (hash(i, 2) - 0.5) * 80.0;
                let y = cp.y + 20.0 - (tm * 28.0 + hash(i, 3) * 40.0) % 40.0;
                draw_line_3d(vec3(x, y, z) * K, vec3(x + 0.3, y + 1.3, z) * K, Color::new(0.8, 0.85, 1.0, 0.5));
            }
        }

        set_default_camera();
        if let Some(r) = &rt {
            if let Some(material) = &self.post {
                // fx tiers now change actual full-screen GPU processing.
                let (sat, contrast, exposure, vignette, sharp) = match st.fx.min(2) {
                    0 => (1.04, 1.025, 1.015, 0.035, 0.025),
                    1 => (1.10, 1.055, 1.035, 0.075, 0.055),
                    _ => (1.16, 1.085, 1.055, 0.115, 0.085),
                };
                material.set_uniform("Grade", vec4(sat, contrast, exposure, vignette));
                material.set_uniform("TexelSize", vec2(1.0 / wh.0 as f32, 1.0 / wh.1 as f32));
                material.set_uniform("Sharpness", sharp);
                gl_use_material(material);
                draw_texture_ex(&r.texture, 0.0, 0.0, WHITE, DrawTextureParams { dest_size: Some(vec2(sw, sh)), flip_y: true, ..Default::default() });
                gl_use_default_material();
            } else {
                // Safe fallback if the device cannot compile the post shader.
                draw_texture_ex(&r.texture, 0.0, 0.0, WHITE, DrawTextureParams { dest_size: Some(vec2(sw, sh)), flip_y: true, ..Default::default() });
            }
        }
        let text = |s: &str, x: f32, y: f32| draw_text_ex(s, x, y, TextParams { font: Some(font), font_size: (u * 0.22) as u16, color: WHITE, ..Default::default() });
        // Clean, high-contrast glass HUD panels.
        draw_rectangle(u * 0.16, u * 0.12, u * 2.45, u * 0.62, Color::new(0.015, 0.035, 0.075, 0.72));
        draw_rectangle(u * 0.16, u * 0.12, u * 0.045, u * 0.62, Color::new(0.12, 0.62, 1.0, 0.95));
        let pad = |r: Rect, s: &str| {
            draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.0, 0.0, 0.0, if held(r) { 0.6 } else { 0.3 }));
            text(s, r.x + r.w * 0.2, r.y + r.h * 0.6);
        };
        let ring = Color::new(1.0, 1.0, 1.0, 0.6);
        match st.ctrl {
            1 => { pad(pad_l, "<"); pad(pad_r, ">"); pad(gas, "ГАЗ"); pad(brk, "ТОРМ"); }
            0 => {
                pad(gas, "ГАЗ"); pad(brk, "ТОРМ");
                draw_circle_lines(stick.x, stick.y, u * 0.85, 8.0, ring);
                let a = -turn * 1.4;
                for k in 0..3 { let t = a + k as f32 * 2.094; draw_line(stick.x, stick.y, stick.x + t.sin() * u * 0.85, stick.y - t.cos() * u * 0.85, 6.0, ring); }
            }
            3 => {
                draw_circle(stick.x, stick.y, u * 0.9, Color::new(0.0, 0.0, 0.0, 0.3));
                let k = if knob.length() > 1.0 { knob.normalize() } else { knob };
                draw_circle(stick.x + k.x * u * 0.9, stick.y + k.y * u * 0.9, u * 0.35, ring);
            }
            _ => { text("Свайп: влево/вправо руль, вверх газ, вниз тормоз", sw * 0.3, sh - u * 0.3); }
        }
        draw_rectangle(o.x - 5.0, o.y - 5.0, n + 10.0, n + 10.0, Color::new(0.015, 0.035, 0.075, 0.78));
        if let Some(t) = &self.tex {
            let span = 900.0f32; // локальный обзор мини-карты, а не вся карта
            let src_size = (span / (2.0 * HALF)) * 1024.0;
            let sx = ((self.pos.x + HALF) / (2.0 * HALF) * 1024.0 - src_size * 0.5).clamp(0.0, 1024.0-src_size);
            let sy = ((self.pos.y + HALF) / (2.0 * HALF) * 1024.0 - src_size * 0.5).clamp(0.0, 1024.0-src_size);
            draw_texture_ex(t, o.x, o.y, WHITE, DrawTextureParams { source: Some(Rect::new(sx, sy, src_size, src_size)), dest_size: Some(vec2(n,n)), ..Default::default() });
        }
        let mini_at = |q: Vec2| o + vec2((q.x-self.pos.x)/900.0+0.5, (q.y-self.pos.y)/900.0+0.5)*n;
        self.draw_plan(&mini_at, n/900.0, (self.pos-vec2(450.0,450.0), self.pos+vec2(450.0,450.0)), Some(Rect::new(o.x, o.y, n, n)));
        if let Some(route) = &self.route {
            for seg in route.windows(2) {
                let conv = |q: Vec2| o + vec2((q.x-self.pos.x)/900.0+0.5, (q.y-self.pos.y)/900.0+0.5)*n;
                let a=conv(seg[0]); let b=conv(seg[1]);
                if let Some((a,b)) = clip_map_line(a,b,Rect::new(o.x,o.y,n,n)) {
                    draw_line(a.x,a.y,b.x,b.y,3.0,Color::new(0.1,0.75,1.0,0.95));
                }
            }
        }
        draw_rectangle_lines(o.x - 2.0, o.y - 2.0, n + 4.0, n + 4.0, 2.0, Color::new(0.18, 0.65, 1.0, 0.9));
        let p = o + (self.pos + HALF) / (2.0 * HALF) * n;
        draw_circle(p.x, p.y, n * 0.035, Color::new(0.1, 0.75, 1.0, 0.28));
        draw_circle(p.x, p.y, n * 0.018, WHITE);
        draw_circle(p.x, p.y, n * 0.011, Color::new(0.08, 0.55, 1.0, 1.0));
        if let Some(dest) = self.destination {
            let q = o + vec2((dest.x-self.pos.x)/900.0+0.5, (dest.y-self.pos.y)/900.0+0.5)*n;
            draw_circle_lines(q.x,q.y,n*0.035,2.5,Color::new(0.1,0.85,1.0,1.0));
        }
        text(&format!("{} км/ч", (self.speed.abs() * 3.6) as i32), u * 1.6, u * 0.4);
        text(&format!("FPS {}", get_fps()), u * 1.6, u * 0.67);
        draw_rectangle(exit.x, exit.y, exit.w, exit.h, Color::new(0.0, 0.0, 0.0, 0.5));
        text("Меню", exit.x + u * 0.25, exit.y + u * 0.33);
        let click = is_mouse_button_released(MouseButton::Left);
        let mouse: Vec2 = mouse_position().into();
        if click && mini.contains(mouse) {
            self.open = true;
            self.speed = 0.0;
            self.center = self.pos;
            self.zoom = sh / 1500.0;
            self.fingers.clear();
        }
        if click && exit.contains(mouse) { Ev::Menu } else { Ev::None }
    }

    fn full_map(&mut self, font: &Font) -> Ev {
        let (sw, sh) = (screen_width(), screen_height());
        let half = vec2(sw, sh) * 0.5;
        let now: Vec<(u64, Vec2)> = touches().iter().filter(|t| !matches!(t.phase, TouchPhase::Ended | TouchPhase::Cancelled))
            .map(|t| (t.id, t.position)).take(2).collect();
        if !now.is_empty() && now.len() == self.fingers.len() && now.iter().zip(&self.fingers).all(|(a, b)| a.0 == b.0) {
            let mid = |f: &[(u64, Vec2)]| f.iter().map(|p| p.1).fold(Vec2::ZERO, |a, b| a + b) / f.len() as f32;
            let held = self.center + (mid(&self.fingers) - half) / self.zoom;
            if now.len() == 2 {
                let k = now[0].1.distance(now[1].1) / self.fingers[0].1.distance(self.fingers[1].1).max(1.0);
                self.zoom = (self.zoom * k).max(sh / (2.2 * HALF)).min(sh / 250.0);
            }
            self.center = (held - (mid(&now) - half) / self.zoom).clamp(vec2(-HALF, -HALF), vec2(HALF, HALF));
        }
        self.fingers = now;
        let (z, c) = (self.zoom, self.center);
        let at = move |p: Vec2| half + (p - c) * z;
        clear_background(Color::new(0.08, 0.1, 0.12, 1.0));
        let o = at(vec2(-HALF, -HALF));
        if let Some(t) = &self.tex { draw_texture_ex(t, o.x, o.y, WHITE, DrawTextureParams { dest_size: Some(Vec2::splat(2.0 * HALF * z)), ..Default::default() }); }
        self.draw_plan(&at, z, (c - half / z, c + half / z), None);
        if let Some(route) = &self.route {
            for seg in route.windows(2) {
                let a=at(seg[0]); let b=at(seg[1]);
                draw_line(a.x,a.y,b.x,b.y, (sh*0.006).max(3.0), Color::new(0.08,0.72,1.0,0.95));
            }
        }
        if let Some(dest) = self.destination {
            let q=at(dest); draw_circle_lines(q.x,q.y,sh*0.018,3.0,Color::new(0.1,0.85,1.0,1.0));
        }
        let text = |s: &str, p: Vec2, size: f32| {
            let size = (sh * size) as u16;
            let w = measure_text(s, Some(font), size, 1.0).width;
            for (d, col) in [(2.0, BLACK), (0.0, WHITE)] {
                draw_text_ex(s, p.x - w / 2.0 + d, p.y + d, TextParams { font: Some(font), font_size: size, color: col, ..Default::default() });
            }
        };
        for n in NAMES { text(n.0, at(vec2(n.1, n.2)), 0.042); }
        for p in &self.m.poi {
            if z > 0.35 || p.1 == "деревня" || (z > 0.12 && p.1 == "Красная площадь") { text(p.1, at(p.0), 0.027); }
        }
        let p = at(self.pos);
        draw_circle(p.x, p.y, sh * 0.018, WHITE);
        draw_circle(p.x, p.y, sh * 0.012, RED);
        let bar = sh * 0.2;
        for i in 0..16 {
            let a = (i as f32 / 15.0).powf(1.5) * 0.92;
            draw_rectangle(0.0, sh - bar + bar * i as f32 / 16.0, sw, bar / 16.0 + 1.0, Color::new(0.0, 0.0, 0.0, a));
        }
        let (rel, mp): (bool, Vec2) = (is_mouse_button_released(MouseButton::Left), mouse_position().into());
        let touch_pick = touches().iter().any(|t| t.phase == TouchPhase::Ended);
        let pick_pos = if rel { Some(mp) } else if touch_pick { touches().iter().find(|t| t.phase == TouchPhase::Ended).map(|t| t.position) } else { None };
        if let Some(q) = pick_pos {
            let menu_y = sh - bar;
            if q.y < menu_y {
                let world = c + (q - half) / z;
                let mut best = None;
                let mut bd = f32::MAX;
                for road in &self.m.roads { for p in &road.pts {
                    let dd = p.distance_squared(world);
                    if dd < bd { bd=dd; best=Some(*p); }
                }}
                if let Some(goal) = best {
                    if let Some(path) = self.m.road_route(self.pos, goal) {
                        self.destination=Some(goal); self.route=Some(path);
                    }
                }
            }
        }
        let mut ev = Ev::None;
        let (ic, dark) = (Color::new(0.93, 0.93, 0.93, 1.0), Color::new(0.08, 0.08, 0.08, 1.0));
        for (i, (fx, name)) in [(0.33f32, "Продолжить"), (0.5, "Настройки"), (0.67, "Выход")].iter().enumerate() {
            let (cx, cy, r) = (sw * fx, sh - bar * 0.58, sh * 0.045);
            match i {
                0 => draw_triangle(vec2(cx - r * 0.7, cy - r), vec2(cx - r * 0.7, cy + r), vec2(cx + r * 0.9, cy), ic),
                1 => { draw_poly(cx, cy, 8, r * 1.2, 0.0, ic); draw_poly(cx, cy, 8, r * 1.2, 22.5, ic); draw_circle(cx, cy, r * 0.5, dark); }
                _ => { draw_rectangle(cx - r * 0.7, cy - r, r * 1.4, r * 2.0, ic); draw_rectangle(cx - r * 0.45, cy - r * 0.8, r * 0.9, r * 1.6, dark); draw_circle(cx + r * 0.2, cy, r * 0.1, ic); }
            }
            text(name, vec2(cx, sh - bar * 0.12), 0.06);
            if rel && Rect::new(cx - sw * 0.08, sh - bar, sw * 0.16, bar).contains(mp) {
                match i { 0 => self.open = false, 1 => ev = Ev::Settings, _ => ev = Ev::Menu }
            }
        }
        for x in [0.415f32, 0.585] { draw_line(sw * x, sh - bar * 0.75, sw * x, sh - bar * 0.1, 2.0, Color::new(1.0, 1.0, 1.0, 0.4)); }
        ev
    }
}
