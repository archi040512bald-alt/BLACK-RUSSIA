use macroquad::models::Vertex;
use macroquad::prelude::*;
use std::collections::HashMap;

const CH: i32 = 192; // чанк, м
const R: i32 = 3; // радиус подгрузки в чанках
const HALF: f32 = 4470.0; // карта ~80 км²
const K: f32 = 0.1; // 1 единица графики = 10 м
pub const SKY: Color = Color::new(0.62, 0.70, 0.80, 1.0);

// центр x, z, половина стороны
const CITIES: [(f32, f32, f32); 6] = [(0.0, 0.0, 1580.0), (-3300.0, -3300.0, 900.0), (3300.0, -3300.0, 900.0),
    (-3300.0, 3300.0, 900.0), (3300.0, 3300.0, 900.0), (0.0, -3500.0, 870.0)];
const VILLAGES: [(f32, f32); 12] = [(-2200.0, 0.0), (2200.0, 0.0), (0.0, 2300.0), (0.0, 3600.0), (-3300.0, -1500.0),
    (-3300.0, 1500.0), (3300.0, -1500.0), (3300.0, 1500.0), (-1700.0, 3300.0), (1700.0, 3300.0), (-1700.0, -3300.0), (1700.0, -3300.0)];
const LAKES: [(f32, f32, f32); 4] = [(-2400.0, -1800.0, 320.0), (2500.0, 2100.0, 420.0), (1500.0, -2300.0, 220.0), (-900.0, 2900.0, 300.0)];

fn hash(a: i32, b: i32) -> u32 {
    let h = (a as u32).wrapping_mul(374761393) ^ (b as u32).wrapping_mul(668265263);
    (h ^ (h >> 13)).wrapping_mul(1274126177) >> 8
}
fn city(x: f32, z: f32) -> Option<usize> {
    CITIES.iter().position(|c| (x - c.0).abs() < c.2 && (z - c.1).abs() < c.2)
}
fn village(x: f32, z: f32) -> bool {
    VILLAGES.iter().any(|v| (x - v.0).abs() < 250.0 && (z - v.1).abs() < 250.0)
}
fn water(x: f32, z: f32) -> bool {
    (z - 1900.0 - 250.0 * (x / 600.0).sin()).abs() < 45.0
        || LAKES.iter().any(|l| (x - l.0).powi(2) + (z - l.1).powi(2) < l.2 * l.2)
}
// расстояние поперёк трассы и координата вдоль неё
fn highway(x: f32, z: f32) -> Option<(f32, f32)> {
    if x.abs() < 100.0 && z.abs() < 100.0 { return None; }
    for l in [-3300.0f32, 0.0, 3300.0] {
        if (z - l).abs() < 14.0 && x.abs() < 3400.0 { return Some((z - l, x)); }
        if (x - l).abs() < 14.0 && z.abs() < 3600.0 { return Some((x - l, z)); }
    }
    // кольцевая (аналог МКАД)
    let m = x.abs().max(z.abs());
    if (m - 1620.0).abs() < 14.0 { return Some((m - 1620.0, if x.abs() > z.abs() { z } else { x })); }
    None
}
fn ground(x: f32, z: f32) -> u32 {
    if let Some((d, t)) = highway(x, z) {
        let d = d.abs();
        if d < 0.5 || (d > 12.0 && d < 13.0) || (d > 6.0 && d < 7.0 && t.rem_euclid(12.0) < 5.0) { return 0xE8E8E8; }
        return 0x3A3D42;
    }
    if water(x, z) { return 0x3F6F99; }
    if x.abs() < 100.0 && z.abs() < 100.0 { return 0x6E5F5C; } // Красная площадь
    if city(x, z).is_some() {
        let (a, b) = (x.rem_euclid(96.0), z.rem_euclid(96.0));
        let (rx, rz) = (a < 12.0, b < 12.0);
        if rx && rz { return 0x44474C; }
        if rx || rz {
            let (across, along) = if rx { (a, b) } else { (b, a) };
            if (along < 16.0 || along > 92.0) && (across as i32) % 2 == 0 { return 0xDDDDDD; } // зебра
            if (along >= 17.0 && along < 18.0) || (along >= 90.0 && along < 91.0) { return 0xFFFFFF; } // стоп-линия
            if across >= 5.5 && across < 6.5 { return 0xD8D8D8; }
            return 0x44474C;
        }
        return if a < 15.0 || a > 93.0 || b < 15.0 || b > 93.0 { 0x8A8A86 } else { 0x56704A };
    }
    for v in VILLAGES.iter() {
        let (dx, dz) = ((x - v.0).abs(), (z - v.1).abs());
        if dx < 250.0 && dz < 250.0 && (dz < 4.0 || dx < 4.0) { return 0x8B6B45; }
    }
    if z < -3000.0 { 0xD9DEE4 } else if z > 3000.0 { 0x9A8038 } else { 0x4C7A3A }
}

fn rgb(c: u32, k: f32) -> Color {
    Color::new((c >> 16) as f32 / 255.0 * k, ((c >> 8) & 255) as f32 / 255.0 * k, (c & 255) as f32 / 255.0 * k, 1.0)
}
#[derive(Default)]
struct Builder { done: Vec<Mesh>, v: Vec<Vertex>, i: Vec<u16> }
impl Builder {
    fn quad(&mut self, p: [Vec3; 4], c: Color) {
        if self.i.len() >= 3600 { self.flush(); }
        let n = self.v.len() as u16;
        for q in p { self.v.push(Vertex::new2(q * K, vec2(0.0, 0.0), c)); }
        self.i.extend_from_slice(&[n, n + 1, n + 2, n, n + 2, n + 3]);
    }
    fn flush(&mut self) {
        if self.v.is_empty() { return; }
        self.done.push(Mesh { vertices: std::mem::take(&mut self.v), indices: std::mem::take(&mut self.i), texture: None });
    }
    // коробка; top < 1.0 сужает верх (крыши, ёлки)
    fn boxy(&mut self, x: f32, y: f32, z: f32, w: f32, h: f32, d: f32, c: u32, top: f32) {
        let p = |sx: f32, up: bool, sz: f32| {
            let k = if up { top } else { 1.0 };
            vec3(x + sx * w * 0.5 * k, if up { y + h } else { y }, z + sz * d * 0.5 * k)
        };
        for (a, b, l) in [((-1.0, -1.0), (1.0, -1.0), 0.8), ((1.0, -1.0), (1.0, 1.0), 0.65),
            ((1.0, 1.0), (-1.0, 1.0), 0.95), ((-1.0, 1.0), (-1.0, -1.0), 0.75)] {
            self.quad([p(a.0, false, a.1), p(b.0, false, b.1), p(b.0, true, b.1), p(a.0, true, a.1)], rgb(c, l));
        }
        if top > 0.0 { self.quad([p(-1.0, true, -1.0), p(1.0, true, -1.0), p(1.0, true, 1.0), p(-1.0, true, 1.0)], rgb(c, 1.1)); }
    }
}
// центр клетки 24 м -> размер здания, если оно там стоит
fn building(x: f32, z: f32, h: u32) -> Option<Vec2> {
    if x.abs() > HALF || z.abs() > HALF || water(x, z) || (x.abs() < 130.0 && z.abs() < 130.0)
        || [(0.0, 0.0), (14.0, 0.0), (-14.0, 0.0), (0.0, 14.0), (0.0, -14.0)].iter().any(|d| highway(x + d.0, z + d.1).is_some()) {
        return None;
    }
    if city(x, z).is_some() {
        let ok = |v: f32| (v - 36.0).abs() < 1.0 || (v - 60.0).abs() < 1.0;
        (ok(x.rem_euclid(96.0)) && ok(z.rem_euclid(96.0))).then(|| vec2(20.0, 18.0))
    } else {
        (village(x, z) && h % 3 == 0 && ground(x, z) != 0x8B6B45).then(|| vec2(10.0, 9.0))
    }
}
fn map_image() -> Texture2D {
    const N: u16 = 2048;
    let mut img = Image::gen_image_color(N, N, BLACK);
    let m = 2.0 * HALF / N as f32;
    for y in 0..N as u32 {
        for x in 0..N as u32 {
            img.set_pixel(x, y, rgb(ground((x as f32 + 0.5) * m - HALF, (y as f32 + 0.5) * m - HALF), 1.0));
        }
    }
    let t = Texture2D::from_image(&img);
    t.set_filter(FilterMode::Linear);
    t
}

struct Chunk { meshes: Vec<Mesh>, walls: Vec<Rect> }

fn build(cx: i32, cz: i32) -> Chunk {
    let (ox, oz) = ((cx * CH) as f32, (cz * CH) as f32);
    let mut b = Builder::default();
    let mut walls = Vec::new();
    // земля: клетки 1 м, одинаковые полосы склеиваются в прямоугольники
    let mut open: Vec<(i32, i32, u32, i32)> = Vec::new();
    for row in 0..=CH {
        let mut runs: Vec<(i32, i32, u32, i32)> = Vec::new();
        if row < CH {
            for i in 0..CH {
                let c = ground(ox + i as f32 + 0.5, oz + row as f32 + 0.5);
                match runs.last_mut() {
                    Some(r) if r.2 == c => r.1 = i + 1,
                    _ => runs.push((i, i + 1, c, row)),
                }
            }
        }
        for r in runs.iter_mut() {
            if let Some(k) = open.iter().position(|o| o.0 == r.0 && o.1 == r.1 && o.2 == r.2) { r.3 = open.swap_remove(k).3; }
        }
        for o in open.drain(..) {
            let (x0, x1, z0, z1) = (ox + o.0 as f32, ox + o.1 as f32, oz + o.3 as f32, oz + row as f32);
            b.quad([vec3(x0, 0.0, z0), vec3(x1, 0.0, z0), vec3(x1, 0.0, z1), vec3(x0, 0.0, z1)], rgb(o.2, 1.0));
        }
        open = runs;
    }
    // здания и деревья
    for gx in 0..8 {
        for gz in 0..8 {
            let (x, z) = (ox + gx as f32 * 24.0 + 12.0, oz + gz as f32 * 24.0 + 12.0);
            let h = hash(cx * 8 + gx, cz * 8 + gz);
            if x.abs() > HALF || z.abs() > HALF || water(x, z) || (x.abs() < 130.0 && z.abs() < 130.0)
                || [(0.0, 0.0), (14.0, 0.0), (-14.0, 0.0), (0.0, 14.0), (0.0, -14.0)].iter().any(|d| highway(x + d.0, z + d.1).is_some()) { continue; }
            if let Some(n) = city(x, z) {
                if building(x, z, h).is_some() {
                    {
                        let height = if n == 0 && h % 9 == 0 { 40.0 } else { 15.0 };
                        let col = [0xC9B59A, 0xB8B8B8, 0xA85C48, 0xD8CFAE, 0x8FA0B0][(h % 5) as usize];
                        b.boxy(x, 0.0, z, 20.0, height, 18.0, col, 1.0);
                        b.boxy(x, height * 0.3, z, 20.3, 1.5, 18.3, 0x33414F, 1.0);
                        b.boxy(x, height * 0.65, z, 20.3, 1.5, 18.3, 0x33414F, 1.0);
                        walls.push(Rect::new(x - 11.0, z - 10.0, 22.0, 20.0));
                    }
                }
            } else if village(x, z) {
                if building(x, z, h).is_some() {
                    b.boxy(x, 0.0, z, 9.0, 4.0, 8.0, 0x8A5A32, 1.0);
                    b.boxy(x, 4.0, z, 10.0, 3.0, 9.0, 0x5B2F2A, 0.0);
                    walls.push(Rect::new(x - 5.5, z - 5.0, 11.0, 10.0));
                }
            } else if h % 2 == 0 {
                let (x, z) = (x + (h / 7 % 14) as f32 - 7.0, z + (h / 97 % 14) as f32 - 7.0);
                if h % 4 == 0 {
                    b.boxy(x, 0.0, z, 0.8, 5.0, 0.8, 0xE4E0D8, 1.0);
                    b.boxy(x, 4.0, z, 6.0, 6.0, 6.0, if z > 3000.0 { 0xC98A24 } else { 0x5E8F3C }, 0.4);
                } else {
                    b.boxy(x, 0.0, z, 6.0, 12.0, 6.0, 0x2F5A36, 0.0);
                }
            }
        }
    }
    // Кремль и собор
    if (cx, cz) == (-1, -1) {
        b.boxy(-106.0, 0.0, -60.0, 6.0, 14.0, 110.0, 0x9C3D30, 1.0);
        b.boxy(-106.0, 0.0, -10.0, 16.0, 36.0, 16.0, 0x9C3D30, 1.0);
        b.boxy(-106.0, 36.0, -10.0, 12.0, 26.0, 12.0, 0x2F6B4F, 0.0);
        b.boxy(-106.0, 61.0, -10.0, 3.0, 3.0, 3.0, 0xD8202A, 1.0);
        walls.push(Rect::new(-115.0, -116.0, 18.0, 115.0));
    }
    if (cx, cz) == (0, 0) {
        for (dx, dz, h, c) in [(0.0, 0.0, 34.0, 0xA8483A), (-12.0, 0.0, 20.0, 0x2E7D5B), (12.0, 0.0, 22.0, 0x2F5FB0), (0.0, 12.0, 18.0, 0xC99A2E)] {
            b.boxy(60.0 + dx, 0.0, 120.0 + dz, 10.0, h, 10.0, 0xA8483A, 1.0);
            b.boxy(60.0 + dx, h, 120.0 + dz, 11.0, 12.0, 11.0, c, 0.0);
        }
        walls.push(Rect::new(43.0, 115.0, 34.0, 24.0));
    }
    b.flush();
    Chunk { meshes: b.done, walls }
}

pub struct World { chunks: HashMap<(i32, i32), Chunk>, pos: Vec2, angle: f32, speed: f32,
    tex: Option<Texture2D>, open: bool, center: Vec2, zoom: f32, fingers: Vec<(u64, Vec2)> }
impl World {
    pub fn new() -> Self { World { chunks: HashMap::new(), pos: vec2(6.0, 160.0), angle: std::f32::consts::PI, speed: 0.0,
        tex: None, open: false, center: Vec2::ZERO, zoom: 0.1, fingers: Vec::new() } }
    // строит до n чанков вокруг машины, возвращает долю готовых
    pub fn load(&mut self, n: usize) -> f32 {
        let (px, pz) = ((self.pos.x / CH as f32).floor() as i32, (self.pos.y / CH as f32).floor() as i32);
        self.chunks.retain(|k, _| (k.0 - px).abs() <= R + 1 && (k.1 - pz).abs() <= R + 1);
        let (mut left, mut ready) = (n, 0);
        for d in 0..=R {
            for x in -d..=d {
                for z in -d..=d {
                    if x.abs().max(z.abs()) != d { continue; }
                    let k = (px + x, pz + z);
                    if !self.chunks.contains_key(&k) && left > 0 { self.chunks.insert(k, build(k.0, k.1)); left -= 1; }
                    if self.chunks.contains_key(&k) { ready += 1; }
                }
            }
        }
        ready as f32 / ((2 * R + 1) * (2 * R + 1)) as f32
    }
    // кадр игры; true = выйти в меню
    pub fn frame(&mut self, font: &Font) -> bool {
        self.load(1);
        let (sw, sh) = (screen_width(), screen_height());
        if self.tex.is_none() { self.tex = Some(map_image()); }
        if self.open { self.full_map(font); return false; }
        let u = sh * 0.2;
        let pads = [Rect::new(u * 0.3, sh - u * 1.3, u, u), Rect::new(u * 1.5, sh - u * 1.3, u, u),
            Rect::new(sw - u * 1.3, sh - u * 1.3, u, u), Rect::new(sw - u * 2.5, sh - u * 1.3, u, u)];
        let ts = touches();
        let held = |r: Rect| ts.iter().any(|t| r.contains(t.position));
        let dt = get_frame_time().min(0.05);
        if held(pads[2]) { self.speed += 12.0 * dt; }
        if held(pads[3]) { self.speed -= 20.0 * dt; }
        self.speed = (self.speed * (1.0 - 0.3 * dt)).max(-8.0).min(38.0);
        let turn = (held(pads[0]) as i32 - held(pads[1]) as i32) as f32;
        self.angle += turn * dt * 1.8 * (self.speed / 10.0).max(-1.0).min(1.0);
        let dir = vec2(self.angle.sin(), self.angle.cos());
        let next = self.pos + dir * self.speed * dt;
        let hit = self.chunks.values().any(|c| c.walls.iter().any(|w| w.contains(next)));
        if hit || water(next.x, next.y) && highway(next.x, next.y).is_none() || next.x.abs() > HALF || next.y.abs() > HALF {
            self.speed = 0.0;
        } else { self.pos = next; }

        clear_background(SKY);
        let car = vec3(self.pos.x, 0.0, self.pos.y);
        let fwd = vec3(dir.x, 0.0, dir.y);
        set_camera(&Camera3D { position: (car - fwd * 14.0 + vec3(0.0, 6.0, 0.0)) * K,
            target: (car + fwd * 8.0) * K, up: vec3(0.0, 1.0, 0.0), ..Default::default() });
        for (k, c) in self.chunks.iter() {
            let mid = vec2((k.0 * CH + CH / 2) as f32, (k.1 * CH + CH / 2) as f32);
            if (mid - self.pos).dot(dir) < -(CH as f32) { continue; } // позади камеры
            for m in &c.meshes { draw_mesh(m); }
        }
        // светофоры рядом: 12 с зелёный, 3 с жёлтый, 15 с красный
        let t = get_time() % 30.0;
        let (ix, iz) = ((self.pos.x / 96.0).floor() as i32, (self.pos.y / 96.0).floor() as i32);
        for i in ix - 1..=ix + 2 {
            for j in iz - 1..=iz + 2 {
                let p = vec3(i as f32 * 96.0 + 13.0, 0.0, j as f32 * 96.0 + 13.0);
                if city(p.x, p.z).is_none() || highway(p.x, p.z).is_some() || (p.x.abs() < 100.0 && p.z.abs() < 100.0) { continue; }
                let col = if t < 12.0 { GREEN } else if t < 15.0 { YELLOW } else { RED };
                draw_cube((p + vec3(0.0, 2.0, 0.0)) * K, vec3(0.3, 4.0, 0.3) * K, None, DARKGRAY);
                draw_cube((p + vec3(0.0, 4.6, 0.0)) * K, vec3(0.8, 1.2, 0.8) * K, None, col);
            }
        }
        // машина из коробок, повёрнутая по курсу
        let mut m = Builder::default();
        m.boxy(0.0, 0.4, 0.0, 2.0, 0.8, 4.4, 0x26282E, 1.0);
        m.boxy(0.0, 1.2, -0.3, 1.8, 0.7, 2.2, 0x44556A, 0.75);
        for x in [-1.0, 1.0] {
            for z in [-1.4, 1.4] { m.boxy(x, 0.0, z, 0.4, 0.7, 0.8, 0x101010, 1.0); }
            m.boxy(x * 0.65, 0.8, -2.22, 0.4, 0.25, 0.1, 0xD02020, 1.0);
        }
        m.flush();
        let rot = Mat3::from_rotation_y(self.angle);
        for mesh in m.done.iter_mut() {
            for v in mesh.vertices.iter_mut() { v.position = rot * v.position + car * K; }
            draw_mesh(mesh);
        }

        set_default_camera();
        let text = |s: &str, x: f32, y: f32| {
            draw_text_ex(s, x, y, TextParams { font: Some(font), font_size: (u * 0.22) as u16, color: WHITE, ..Default::default() });
        };
        for (r, s) in pads.iter().zip(["<", ">", "ГАЗ", "ТОРМ"]) {
            draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.0, 0.0, 0.0, if held(*r) { 0.6 } else { 0.3 }));
            text(s, r.x + r.w * 0.2, r.y + r.h * 0.6);
        }
        let n = u * 1.4;
        let map = |x: f32, z: f32| vec2(sw - n - 20.0 + (x + HALF) / (2.0 * HALF) * n, 20.0 + (z + HALF) / (2.0 * HALF) * n);
        let o = map(-HALF, -HALF);
        if let Some(t) = &self.tex {
            draw_texture_ex(t, o.x, o.y, WHITE, DrawTextureParams { dest_size: Some(vec2(n, n)), ..Default::default() });
        }
        let p = map(self.pos.x, self.pos.y);
        draw_circle(p.x, p.y, n * 0.03, RED);
        text(&format!("{} км/ч   FPS {}", (self.speed.abs() * 3.6) as i32, get_fps()), u * 1.6, u * 0.4);
        let exit = Rect::new(20.0, 20.0, u * 1.2, u * 0.5);
        draw_rectangle(exit.x, exit.y, exit.w, exit.h, Color::new(0.0, 0.0, 0.0, 0.5));
        text("Меню", exit.x + u * 0.25, exit.y + u * 0.33);
        let click = is_mouse_button_released(MouseButton::Left);
        if click && Rect::new(o.x, o.y, n, n).contains(mouse_position().into()) {
            self.open = true;
            self.speed = 0.0;
            self.center = self.pos;
            self.zoom = sh / 2500.0;
            self.fingers.clear();
        }
        click && exit.contains(mouse_position().into())
    }

    fn full_map(&mut self, font: &Font) {
        let (sw, sh) = (screen_width(), screen_height());
        let half = vec2(sw, sh) * 0.5;
        // один палец двигает, два пальца зумят
        let now: Vec<(u64, Vec2)> = touches().iter()
            .filter(|t| !matches!(t.phase, TouchPhase::Ended | TouchPhase::Cancelled))
            .map(|t| (t.id, t.position)).take(2).collect();
        if !now.is_empty() && now.len() == self.fingers.len() && now.iter().zip(&self.fingers).all(|(a, b)| a.0 == b.0) {
            let mid = |f: &[(u64, Vec2)]| f.iter().map(|p| p.1).fold(Vec2::ZERO, |a, b| a + b) / f.len() as f32;
            let held = self.center + (mid(&self.fingers) - half) / self.zoom;
            if now.len() == 2 {
                let k = now[0].1.distance(now[1].1) / self.fingers[0].1.distance(self.fingers[1].1).max(1.0);
                self.zoom = (self.zoom * k).max(sh / (2.2 * HALF)).min(sh / 250.0);
            }
            self.center = held - (mid(&now) - half) / self.zoom;
            self.center = self.center.clamp(vec2(-HALF, -HALF), vec2(HALF, HALF));
        }
        self.fingers = now;

        let (z, c) = (self.zoom, self.center);
        let at = |x: f32, y: f32| half + (vec2(x, y) - c) * z;
        clear_background(Color::new(0.08, 0.1, 0.12, 1.0));
        let o = at(-HALF, -HALF);
        if let Some(t) = &self.tex {
            draw_texture_ex(t, o.x, o.y, WHITE, DrawTextureParams { dest_size: Some(Vec2::splat(2.0 * HALF * z)), ..Default::default() });
        }
        // здания в видимой части (при сильном отдалении города просто заштрихованы)
        if z > 0.25 {
            let (a, b) = (c - half / z, c + half / z);
            for i in (a.x / 24.0).floor() as i32..=(b.x / 24.0).floor() as i32 {
                for j in (a.y / 24.0).floor() as i32..=(b.y / 24.0).floor() as i32 {
                    let (x, y) = (i as f32 * 24.0 + 12.0, j as f32 * 24.0 + 12.0);
                    if let Some(s) = building(x, y, hash(i, j)) {
                        let p = at(x - s.x / 2.0, y - s.y / 2.0);
                        draw_rectangle(p.x, p.y, s.x * z, s.y * z, Color::new(0.85, 0.72, 0.55, 1.0));
                    }
                }
            }
            for (x, y, w, h) in [(-109.0, -115.0, 6.0, 115.0), (43.0, 115.0, 34.0, 24.0)] {
                let p = at(x, y);
                draw_rectangle(p.x, p.y, w * z, h * z, Color::new(0.75, 0.2, 0.15, 1.0));
            }
        } else {
            for k in CITIES {
                let p = at(k.0 - k.2, k.1 - k.2);
                draw_rectangle(p.x, p.y, k.2 * 2.0 * z, k.2 * 2.0 * z, Color::new(0.85, 0.72, 0.55, 0.3));
            }
        }
        let text = |s: &str, p: Vec2, size: f32| {
            let size = (sh * size) as u16;
            let w = measure_text(s, Some(font), size, 1.0).width;
            for (d, col) in [(2.0, BLACK), (0.0, WHITE)] {
                draw_text_ex(s, p.x - w / 2.0 + d, p.y + d, TextParams { font: Some(font), font_size: size, color: col, ..Default::default() });
            }
        };
        let names = ["Москва", "Промышленный", "Курортный", "Военный", "Студенческий", "Портовый"];
        for (k, name) in CITIES.iter().zip(names) { text(name, at(k.0, k.1 - k.2 * 0.5), 0.04); }
        for (i, v) in VILLAGES.iter().enumerate() { text(&format!("дер. {}", i + 1), at(v.0, v.1), 0.028); }
        if z > 0.15 {
            text("Красная площадь", at(0.0, 60.0), 0.03);
        }
        let p = at(self.pos.x, self.pos.y);
        draw_circle(p.x, p.y, sh * 0.018, WHITE);
        draw_circle(p.x, p.y, sh * 0.012, RED);
        let close = Rect::new(20.0, 20.0, sh * 0.28, sh * 0.11);
        draw_rectangle(close.x, close.y, close.w, close.h, Color::new(0.0, 0.0, 0.0, 0.75));
        text("Закрыть", close.center(), 0.045);
        if is_mouse_button_released(MouseButton::Left) && close.contains(mouse_position().into()) { self.open = false; }
    }
}
