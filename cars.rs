// Машины: загрузка готовой модели (car.bin) и, позже, NPC-трафик.
use macroquad::models::Vertex;
use macroquad::prelude::*;

struct Draw { v: Vec<Vertex>, i: Vec<u16>, tex: Option<Texture2D>, kind: u8, n: Vec<Vec3>, shade: Vec<f32>, base: [f32; 3], paint: bool }
pub struct CarModel { draws: Vec<Draw>, wheels: [Vec3; 4] }

struct Rd<'a> { b: &'a [u8], o: usize }
impl<'a> Rd<'a> {
    fn bytes(&mut self, n: usize) -> &'a [u8] { let s = &self.b[self.o..self.o + n]; self.o += n; s }
    fn u8(&mut self) -> u8 { self.bytes(1)[0] }
    fn i16(&mut self) -> i16 { let b = self.bytes(2); i16::from_le_bytes([b[0], b[1]]) }
    fn u16(&mut self) -> u16 { self.i16() as u16 }
    fn u32(&mut self) -> u32 { let b = self.bytes(4); u32::from_le_bytes([b[0], b[1], b[2], b[3]]) }
    fn f32(&mut self) -> f32 { f32::from_bits(self.u32()) }
}

impl CarModel {
    // paint: цвет кузова 0xRRGGBB
    pub fn load(paint: u32) -> CarModel {
        let mut r = Rd { b: include_bytes!("car.bin"), o: 0 };
        let nt = r.u8();
        let mut texs = Vec::new();
        for _ in 0..nt {
            let n = r.u32() as usize;
            let t = Texture2D::from_file_with_format(r.bytes(n), None);
            t.set_filter(FilterMode::Linear);
            texs.push(t);
        }
        r.f32(); r.f32(); r.f32(); r.f32();
        let mut wheels = [Vec3::ZERO; 4];
        for w in wheels.iter_mut() { *w = vec3(r.f32(), r.f32(), r.f32()); }
        let base = |c: u32, s: u32| ((c >> s) & 255) as f32 / 255.0;
        let nd = r.u32();
        let mut draws = Vec::new();
        for _ in 0..nd {
            let kind = r.u8();
            let tex = r.i16();
            let is_paint = r.u8() == 1;
            let col = [r.u8(), r.u8(), r.u8(), r.u8()];
            let (nv, ni) = (r.u32() as usize, r.u32() as usize);
            let c = if is_paint { [base(paint, 16), base(paint, 8), base(paint, 0)] }
                else { [col[0] as f32 / 255.0, col[1] as f32 / 255.0, col[2] as f32 / 255.0] };
            let mut v = Vec::with_capacity(nv);
            let mut shade = Vec::with_capacity(nv);
            for _ in 0..nv {
                let p = vec3(r.i16() as f32 / 4000.0, r.i16() as f32 / 4000.0, r.i16() as f32 / 4000.0);
                let uv = vec2(r.i16() as f32 / 2048.0, r.i16() as f32 / 2048.0);
                let s = r.i16() as f32 / 200.0;
                shade.push(s);
                v.push(Vertex::new2(p, uv, Color::new(c[0] * s, c[1] * s, c[2] * s, col[3] as f32 / 255.0)));
            }
            let i: Vec<u16> = (0..ni * 3).map(|_| r.u16()).collect();
            // нормали вершин: нужны для отражений
            let mut n = vec![Vec3::ZERO; nv];
            for t in i.chunks(3) {
                let (a, b, cc) = (t[0] as usize, t[1] as usize, t[2] as usize);
                let f = (v[b].position - v[a].position).cross(v[cc].position - v[a].position);
                n[a] += f; n[b] += f; n[cc] += f;
            }
            for (k, x) in n.iter_mut().enumerate() {
                let m = x.normalize_or_zero();
                *x = if m.dot(v[k].position - vec3(0.0, 0.7, 0.0)) < 0.0 { -m } else { m };
            }
            draws.push(Draw { v, i, tex: if tex >= 0 { Some(texs[tex as usize].clone()) } else { None }, kind, n, shade, base: c, paint: is_paint });
        }
        CarModel { draws, wheels }
    }

    // at: низ машины на земле, yaw: курс, spin: вращение колёс, steer: поворот передних колёс
    pub fn draw(&self, at: Vec3, yaw: f32, spin: f32, steer: f32, pitch: f32, roll: f32, k: f32, scale: f32, cam: Option<Vec3>, ao_quality: usize, gi_quality: usize) {
        let rot = Vec2::from_angle(-yaw);
        let place0 = |p: Vec3| { let p = p * scale; let r = rot.rotate(vec2(p.x, p.z)); at + vec3(r.x, p.y, r.y) };
        let (sc, ss) = (spin.cos(), spin.sin());
        let (tc, ts) = (steer.cos(), steer.sin());
        for pass in 0..2u8 {
            for d in &self.draws {
                if (d.kind == 1) != (pass == 1) { continue; }
                let n = if d.kind == 2 { 4 } else { 1 };
                for w in 0..n {
                    let mut vs = d.v.clone();
                    let gloss = cam.is_some() && d.kind != 2 && (d.paint || d.kind == 1);
                    for (vi, v) in vs.iter_mut().enumerate() {
                        let mut p = v.position;
                        if d.kind == 2 {
                            if self.wheels[w].x > 0.0 { p.x = -p.x; p.z = -p.z; }
                            p = vec3(p.x, p.y * sc - p.z * ss, p.y * ss + p.z * sc);
                            if w == 0 || w == 3 { p = vec3(p.x * tc + p.z * ts, p.y, -p.x * ts + p.z * tc); }
                            p += self.wheels[w];
                        }
                        // Наклон кузова вокруг поперечной и продольной осей.
                        let (cp, sp) = (pitch.cos(), pitch.sin());
                        let (cr, sr) = (roll.cos(), roll.sin());
                        p = vec3(p.x, p.y * cp - p.z * sp, p.y * sp + p.z * cp);
                        p = vec3(p.x * cr - p.y * sr, p.x * sr + p.y * cr, p.z);
                        let wp = place0(p);
                        if gloss {
                            let mut nl = d.n[vi];
                            nl = vec3(nl.x, nl.y * cp - nl.z * sp, nl.y * sp + nl.z * cp);
                            nl = vec3(nl.x * cr - nl.y * sr, nl.x * sr + nl.y * cr, nl.z);
                            let nr = rot.rotate(vec2(nl.x, nl.z));
                            let view = (cam.unwrap() - wp).normalize_or_zero();
                            let ao = if ao_quality == 0 { 1.0 } else {
                                let lower = (p.y / 1.15).clamp(0.0, 1.0);
                                let underside = (1.0 - nl.y.max(0.0)) * 0.10;
                                (1.0 - (0.10 + underside) * (ao_quality as f32 / 2.0) * (1.0 - lower * 0.45)).max(0.72)
                            };
                            let gi = [0.0, 0.06, 0.12][gi_quality.min(2)];
                            let col = shine(d.base, d.shade[vi], vec3(nr.x, nl.y, nr.y), view, d.kind == 1, ao, gi);
                            *v = Vertex::new2(wp * k, v.uv, col);
                        } else { v.position = wp * k; }
                    }
                    draw_mesh(&Mesh { vertices: vs, indices: d.i.clone(), texture: d.tex.clone() });
                }
            }
        }
    }

    // Мягкая контактная тень по силуэту кузова. На высоком качестве
    // несколько слегка расширенных полупрозрачных слоёв имитируют мягкий край.
    pub fn draw_shadow(&self, at: Vec3, yaw: f32, k: f32, scale: f32, quality: usize) {
        let rot = Vec2::from_angle(-yaw);
        let layers: &[(f32, f32, f32)] = if quality >= 2 {
            &[(1.10, 0.045, 0.20), (1.06, 0.065, 0.24), (1.025, 0.085, 0.28), (1.0, 0.10, 0.30)]
        } else {
            &[(1.045, 0.075, 0.25), (1.0, 0.12, 0.28)]
        };
        for &(spread, lift, alpha) in layers {
            for d in self.draws.iter().filter(|d| d.kind == 0) {
                let vs: Vec<Vertex> = d.v.iter().map(|v| {
                    let p = v.position * scale;
                    let r = rot.rotate(vec2(p.x * spread + p.y * 0.4, p.z * spread + p.y * 0.4));
                    Vertex::new2(
                        vec3(at.x + r.x, at.y + lift, at.z + r.y) * k,
                        Vec2::ZERO,
                        Color::new(0.018, 0.022, 0.03, alpha),
                    )
                }).collect();
                draw_mesh(&Mesh { vertices: vs, indices: d.i.clone(), texture: None });
            }
        }
    }
}

// освещение лака и стекла: отражение неба и земли по углу обзора (Френель), блик солнца
fn shine(base: [f32; 3], shade: f32, n: Vec3, v: Vec3, glass: bool, ao: f32, gi: f32) -> Color {
    let sun = vec3(0.4, 0.75, 0.5).normalize();
    let nv = n.dot(v).max(0.0);
    let r = n * (2.0 * n.dot(v)) - v;
    let f = 0.04 + 0.96 * (1.0 - nv).powi(5);
    let t = r.y.max(0.0).powf(0.55);
    let sky = vec3(0.78 - 0.34 * t, 0.88 - 0.27 * t, 1.0 - 0.12 * t);
    let ground = vec3(0.24, 0.27, 0.22);
    let g = ((r.y + 0.16) / 0.32).max(0.0).min(1.0);
    let band = (-(r.y - 0.10).powi(2) / 0.010).exp() * 0.62;
    let env = ground.lerp(sky, g) + Vec3::splat(band) + vec3(0.10, 0.12, 0.09) * gi;
    let sun_dot = r.dot(sun).max(0.0);
    let spec = sun_dot.powf(64.0) * 0.95;
    let broad = sun_dot.powf(9.0) * 0.12;
    let diff = 0.62 + 0.38 * n.dot(sun).max(0.0);
    let (b, refl) = if glass { (vec3(0.035, 0.055, 0.075), 0.18 + 0.78 * f) }
        else { (vec3(base[0], base[1], base[2]) * shade * diff, 0.12 + 0.82 * f) };
    let c = (b * (1.0 - refl) + env * refl) * ao
        + Vec3::splat(spec * if glass { 0.95 } else { 1.15 } + broad);
    Color::new(c.x.min(1.0), c.y.min(1.0), c.z.min(1.0), if glass { (0.5 + 0.5 * refl).min(1.0) } else { 1.0 })
}
