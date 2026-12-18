// Машины: загрузка готовой модели (car.bin) и, позже, NPC-трафик.
use macroquad::models::Vertex;
use macroquad::prelude::*;

struct Draw { v: Vec<Vertex>, i: Vec<u16>, tex: Option<Texture2D>, kind: u8 }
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
            for _ in 0..nv {
                let p = vec3(r.i16() as f32 / 4000.0, r.i16() as f32 / 4000.0, r.i16() as f32 / 4000.0);
                let uv = vec2(r.i16() as f32 / 2048.0, r.i16() as f32 / 2048.0);
                let s = r.i16() as f32 / 200.0;
                v.push(Vertex::new2(p, uv, Color::new(c[0] * s, c[1] * s, c[2] * s, col[3] as f32 / 255.0)));
            }
            let i = (0..ni * 3).map(|_| r.u16()).collect();
            draws.push(Draw { v, i, tex: if tex >= 0 { Some(texs[tex as usize].clone()) } else { None }, kind });
        }
        CarModel { draws, wheels }
    }

    // at: низ машины на земле, yaw: курс, spin: вращение колёс, steer: поворот передних колёс
    pub fn draw(&self, at: Vec3, yaw: f32, spin: f32, steer: f32, k: f32, scale: f32) {
        let rot = Vec2::from_angle(-yaw);
        let place = |p: Vec3| { let p = p * scale; let r = rot.rotate(vec2(p.x, p.z)); (at + vec3(r.x, p.y, r.y)) * k };
        let (sc, ss) = (spin.cos(), spin.sin());
        let (tc, ts) = (steer.cos(), steer.sin());
        for pass in 0..2u8 {
            for d in &self.draws {
                if (d.kind == 1) != (pass == 1) { continue; }
                let n = if d.kind == 2 { 4 } else { 1 };
                for w in 0..n {
                    let mut vs = d.v.clone();
                    for v in vs.iter_mut() {
                        let mut p = v.position;
                        if d.kind == 2 {
                            if self.wheels[w].x > 0.0 { p.x = -p.x; p.z = -p.z; }
                            p = vec3(p.x, p.y * sc - p.z * ss, p.y * ss + p.z * sc);
                            if w == 0 || w == 3 { p = vec3(p.x * tc + p.z * ts, p.y, -p.x * ts + p.z * tc); }
                            p += self.wheels[w];
                        }
                        v.position = place(p);
                    }
                    draw_mesh(&Mesh { vertices: vs, indices: d.i.clone(), texture: d.tex.clone() });
                }
            }
        }
    }

    // плоская тень кузова на земле (режим «Ультра»)
    pub fn draw_shadow(&self, at: Vec3, yaw: f32, k: f32, scale: f32) {
        let rot = Vec2::from_angle(-yaw);
        for d in self.draws.iter().filter(|d| d.kind == 0) {
            let vs: Vec<Vertex> = d.v.iter().map(|v| {
                let p = v.position * scale;
                let r = rot.rotate(vec2(p.x + p.y * 0.4, p.z + p.y * 0.4));
                Vertex::new2(vec3(at.x + r.x, at.y + 0.1, at.z + r.y) * k, Vec2::ZERO, Color::new(0.0, 0.0, 0.0, 0.3))
            }).collect();
            draw_mesh(&Mesh { vertices: vs, indices: d.i.clone(), texture: None });
        }
    }

    // отражение неба на кузове (режим «Ультра»): светлая плёнка на верхних поверхностях
    pub fn draw_sheen(&self, at: Vec3, yaw: f32, k: f32, scale: f32) {
        let rot = Vec2::from_angle(-yaw);
        for d in self.draws.iter().filter(|d| d.kind == 0) {
            let vs: Vec<Vertex> = d.v.iter().map(|v| {
                let p = v.position * scale * 1.025;
                let r = rot.rotate(vec2(p.x, p.z));
                let a = ((v.position.y - 0.45) / 1.0).max(0.0).min(1.0) * 0.3;
                Vertex::new2((at + vec3(r.x, p.y, r.y)) * k, Vec2::ZERO, Color::new(0.78, 0.88, 1.0, a))
            }).collect();
            draw_mesh(&Mesh { vertices: vs, indices: d.i.clone(), texture: None });
        }
    }
}
