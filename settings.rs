use macroquad::prelude::*;

#[derive(Clone)]
pub struct Settings {
    pub volume: f32, pub fps: u32, pub cam_h: usize, pub cam_zoom: bool, pub refl: usize, pub shadow: usize,
    pub res: u32, pub aa: bool, pub water: usize, pub fx: usize, pub dist: usize, pub ctrl: usize,
    pub texture: usize, pub lighting: usize, pub grass: usize, pub sky: usize, pub ao: usize, pub gi: usize,
}
impl Default for Settings {
    fn default() -> Self {
        Settings { volume: 1.0, fps: 165, cam_h: 0, cam_zoom: true, refl: 0, shadow: 0, res: 100, aa: false, water: 2, fx: 1, dist: 1, ctrl: 1, texture: 1, lighting: 1, grass: 1, sky: 1, ao: 1, gi: 1 }
    }
}
fn path() -> String {
    #[cfg(target_os = "android")]
    { let d = "/data/data/ru.freeride.blackrussia/files"; let _ = std::fs::create_dir_all(d); format!("{}/settings.txt", d) }
    #[cfg(not(target_os = "android"))]
    { "settings.txt".to_string() }
}
pub fn load() -> Settings {
    let mut s = Settings::default();
    if let Ok(t) = std::fs::read_to_string(path()) {
        let v: Vec<f32> = t.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if v.len() >= 12 {
            s = Settings { volume: v[0].max(0.0).min(1.0), fps: (v[1] as u32).max(30).min(240), cam_h: (v[2] as usize).min(2), cam_zoom: v[3] > 0.5,
                refl: (v[4] as usize).min(2), shadow: (v[5] as usize).min(2), res: (v[6] as u32).max(30).min(100), aa: v[7] > 0.5,
                water: (v[8] as usize).min(4), fx: (v[9] as usize).min(2), dist: (v[10] as usize).min(2), ctrl: (v[11] as usize).min(3),
                texture: if v.len() > 12 { (v[12] as usize).min(2) } else { 1 },
                lighting: if v.len() > 13 { (v[13] as usize).min(2) } else { 1 },
                grass: if v.len() > 14 { (v[14] as usize).min(2) } else { 1 },
                sky: if v.len() > 15 { (v[15] as usize).min(2) } else { 1 },
                ao: if v.len() > 16 { (v[16] as usize).min(2) } else { 1 },
                gi: if v.len() > 17 { (v[17] as usize).min(2) } else { 1 } };
        }
    }
    s
}
pub fn save(s: &Settings) {
    let t = format!("{} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}", s.volume, s.fps, s.cam_h, s.cam_zoom as u8, s.refl, s.shadow, s.res, s.aa as u8, s.water, s.fx, s.dist, s.ctrl, s.texture, s.lighting, s.grass, s.sky, s.ao, s.gi);
    let _ = std::fs::write(path(), t);
}
pub enum Act { None, Back, Apply }
pub struct SettingsUi { pub work: Settings, tab: usize, hz: u32 }

const TABS: [(&str, f32); 5] = [("Аудио", 627.0), ("Игра", 816.0), ("Камера", 1019.0), ("Графика", 1243.0), ("Управление", 1477.0)];
const BLUE: Color = Color::new(0.3, 0.5, 1.0, 1.0);

struct Ctx<'a> { s: f32, o: Vec2, m: Vec2, press: bool, down: bool, font: &'a Font }
impl<'a> Ctx<'a> {
    fn p(&self, x: f32, y: f32) -> Vec2 { self.o + vec2(x, y) * self.s }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32, c: Color) { let p = self.p(x, y); draw_rectangle(p.x, p.y, w * self.s, h * self.s, c); }
    fn frame(&self, x: f32, y: f32, w: f32, h: f32, c: Color) { let p = self.p(x, y); draw_rectangle_lines(p.x, p.y, w * self.s, h * self.s, 5.0 * self.s, c); }
    fn text(&self, t: &str, x: f32, y: f32, size: f32, align: f32, c: Color) {
        let sz = (size * self.s) as u16;
        let d = measure_text(t, Some(self.font), sz, 1.0);
        let p = self.p(x, y);
        draw_text_ex(t, p.x - d.width * align, p.y + d.offset_y * 0.5, TextParams { font: Some(self.font), font_size: sz, color: c, ..Default::default() });
    }
    fn hit(&self, x: f32, y: f32, w: f32, h: f32) -> bool { self.m.x >= x && self.m.x <= x + w && self.m.y >= y && self.m.y <= y + h }
    fn row(&self, y: f32, label: &str) {
        self.rect(273.0, y, 1127.0, 52.0, Color::new(0.03, 0.06, 0.22, 0.8));
        self.text(label, 298.0, y + 26.0, 36.0, 0.0, WHITE);
    }
    // t: 0..1; steps > 0 — ступенчатый ползунок
    fn slider(&self, y: f32, label: &str, t: &mut f32, steps: usize, fmt: &dyn Fn(f32) -> String) {
        self.row(y, label);
        if self.down && self.hit(900.0, y, 500.0, 52.0) {
            *t = ((self.m.x - 960.0) / 410.0).max(0.0).min(1.0);
            if steps > 1 { *t = (*t * (steps - 1) as f32).round() / (steps - 1) as f32; }
        }
        self.rect(960.0, y + 22.0, 410.0, 8.0, Color::new(0.35, 0.4, 0.65, 1.0));
        self.rect(960.0, y + 22.0, 410.0 * *t, 8.0, BLUE);
        let k = self.p(960.0 + 410.0 * *t, y + 26.0);
        draw_circle(k.x, k.y, 17.0 * self.s, WHITE);
        self.text(&fmt(*t), 930.0, y + 26.0, 32.0, 1.0, WHITE);
    }
    fn select(&self, y: f32, label: &str, i: &mut usize, opts: &[&str]) {
        self.row(y, label);
        self.rect(948.0, y + 3.0, 437.0, 46.0, Color::new(0.02, 0.04, 0.15, 1.0));
        if self.press && self.hit(948.0, y, 120.0, 52.0) { *i = (*i + opts.len() - 1) % opts.len(); }
        if self.press && self.hit(1265.0, y, 120.0, 52.0) { *i = (*i + 1) % opts.len(); }
        self.text("<", 985.0, y + 26.0, 38.0, 0.5, WHITE);
        self.text(">", 1350.0, y + 26.0, 38.0, 0.5, WHITE);
        self.text(opts[*i], 1166.0, y + 26.0, 34.0, 0.5, WHITE);
    }
    fn toggle(&self, y: f32, label: &str, v: &mut bool) {
        self.row(y, label);
        if self.press && self.hit(1180.0, y, 220.0, 52.0) { *v = !*v; }
        self.text(if *v { "Вкл" } else { "Выкл" }, 1250.0, y + 26.0, 34.0, 1.0, WHITE);
        self.rect(1297.0, y + 9.0, 88.0, 34.0, if *v { BLUE } else { Color::new(0.35, 0.4, 0.65, 1.0) });
        let k = self.p(if *v { 1365.0 } else { 1317.0 }, y + 26.0);
        draw_circle(k.x, k.y, 16.0 * self.s, WHITE);
    }
}

impl SettingsUi {
    pub fn new(cur: &Settings, hz: u32) -> Self {
        let mut work = cur.clone();
        work.fps = work.fps.max(30).min(hz);
        SettingsUi { work, tab: 0, hz }
    }
    pub fn frame(&mut self, bg: &Texture2D, font: &Font) -> Act {
        let (sw, sh) = (screen_width(), screen_height());
        let s = (sw / 1672.0).min(sh / 941.0);
        let o = vec2((sw - 1672.0 * s) / 2.0, (sh - 941.0 * s) / 2.0);
        draw_texture_ex(bg, 0.0, 0.0, WHITE, DrawTextureParams { dest_size: Some(vec2(sw, sh)), ..Default::default() });
        let mp: Vec2 = mouse_position().into();
        let c = Ctx { s, o, m: (mp - o) / s, press: is_mouse_button_pressed(MouseButton::Left), down: is_mouse_button_down(MouseButton::Left), font };
        c.text("Настройки", 75.0, 100.0, 92.0, 0.0, WHITE);
        c.rect(0.0, 168.0, 1672.0, 2.0, Color::new(0.8, 0.85, 1.0, 0.7));
        for (i, (name, x)) in TABS.iter().enumerate() {
            let on = i == self.tab;
            c.text(name, *x, 127.0, 38.0, 0.5, if on { WHITE } else { Color::new(0.62, 0.68, 0.92, 1.0) });
            if on { c.rect(x - 65.0, 163.0, 130.0, 5.0, BLUE); }
            if c.press && c.hit(x - 90.0, 60.0, 180.0, 110.0) { self.tab = i; }
        }
        let (w, hz) = (&mut self.work, self.hz);
        let mut y = 245.0;
        let mut next = || { let v = y; y += if self.tab == 3 { 52.0 } else { 76.0 }; v };
        match self.tab {
            0 => { let mut t = w.volume; c.slider(next(), "Громкость", &mut t, 0, &|t| format!("{}%", (t * 100.0).round() as u32)); w.volume = t; }
            1 => {
                let span = (hz - 30) as f32;
                let mut t = (w.fps as f32 - 30.0) / span;
                c.slider(next(), "Максимальный FPS", &mut t, 0, &|t| format!("{}", 30 + (t * span).round() as u32));
                w.fps = 30 + (t * span).round() as u32;
            }
            2 => {
                c.select(next(), "Высота камеры", &mut w.cam_h, &["Низко", "Средне", "Высоко"]);
                c.toggle(next(), "Приближение камеры", &mut w.cam_zoom);
            }
            3 => {
                c.select(next(), "Отражения машин", &mut w.refl, &["Выкл", "Улучшенные", "Ультра"]);
                c.select(next(), "Тени", &mut w.shadow, &["Быстрые", "Мягкие", "Максимальные"]);
                let mut t = (w.res as f32 - 30.0) / 70.0;
                c.slider(next(), "Разрешение", &mut t, 0, &|t| format!("{}%", 30 + (t * 70.0).round() as u32));
                w.res = 30 + (t * 70.0).round() as u32;
                c.toggle(next(), "Сглаживание (после перезапуска)", &mut w.aa);
                let mut t = w.water as f32 / 4.0;
                c.slider(next(), "Качество воды", &mut t, 5, &|t| ["Минимальное", "Низкое", "Среднее", "Высокое", "Ультра"][(t * 4.0).round() as usize].to_string());
                w.water = (t * 4.0).round() as usize;
                c.select(next(), "Качество эффектов", &mut w.fx, &["Низкое", "Среднее", "Высокое"]);
                c.select(next(), "Дальность прорисовки", &mut w.dist, &["Низкое", "Среднее", "Высокое"]);
                c.select(next(), "Детализация текстур", &mut w.texture, &["Низкая", "Средняя", "Высокая"]);
                c.select(next(), "Качество освещения", &mut w.lighting, &["Экономное", "Улучшенное", "Высокое"]);
                c.select(next(), "Детализация травы", &mut w.grass, &["Выкл", "Средняя", "Высокая"]);
                c.select(next(), "Облака и небо", &mut w.sky, &["Простое", "Улучшенное", "Высокое"]);
                c.select(next(), "Ambient Occlusion", &mut w.ao, &["Выкл", "Среднее", "Высокое"]);
                c.select(next(), "Глобальное освещение", &mut w.gi, &["Экономное", "Улучшенное", "Высокое"]);
            }
            _ => {
                let y = next();
                let names = ["Руль", "Кнопки", "Пролистывание", "Джойстик"];
                c.row(y, "Способ управления");
                c.rect(948.0, y + 4.0, 437.0, 54.0, Color::new(0.02, 0.04, 0.15, 1.0));
                c.text(names[w.ctrl], 1166.0, y + 26.0, 34.0, 0.5, WHITE);
                if c.press && c.hit(273.0, y, 1127.0, 52.0) { w.ctrl = (w.ctrl + 1) % 4; }
                c.text("Нажми на строку, чтобы сменить способ", 298.0, y + 105.0, 28.0, 0.0, Color::new(0.7, 0.75, 0.95, 1.0));
            }
        }
        let rel = is_mouse_button_released(MouseButton::Left);
        let mut act = Act::None;
        for (x, w, name, a) in [(60.0, 300.0, "Назад", Act::Back), (1298.0, 314.0, "Применить", Act::Apply)] {
            c.rect(x, 850.0, w, 65.0, Color::new(0.02, 0.04, 0.16, 0.9));
            c.frame(x, 850.0, w, 65.0, BLUE);
            c.text(name, x + w / 2.0, 883.0, 36.0, 0.5, WHITE);
            if rel && c.hit(x, 850.0, w, 65.0) { act = a; }
        }
        act
    }
}
