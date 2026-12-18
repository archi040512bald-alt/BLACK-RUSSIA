mod cars;
mod settings;
mod world;
use macroquad::prelude::*;
use settings::{Act, Settings, SettingsUi};
use std::time::{Duration, Instant};
use world::Ev;

#[derive(PartialEq, Clone, Copy)]
enum Screen { Menu, Settings, Loading, Game }

fn conf() -> Conf {
    Conf { window_title: "Black Russia".into(), fullscreen: true, sample_count: if settings::load().aa { 4 } else { 1 }, ..Default::default() }
}

fn label(text: &str, font: &Font, cx: f32, cy: f32, size: f32) {
    let size = size as u16;
    let d = measure_text(text, Some(font), size, 1.0);
    draw_text_ex(text, cx - d.width / 2.0, cy + d.offset_y / 2.0,
        TextParams { font: Some(font), font_size: size, color: WHITE, ..Default::default() });
}

fn tex(bytes: &[u8]) -> Texture2D {
    let t = Texture2D::from_file_with_format(bytes, None);
    t.set_filter(FilterMode::Linear);
    t
}

#[macroquad::main(conf)]
async fn main() {
    let bg = tex(include_bytes!("bg.png"));
    let load = tex(include_bytes!("load.png"));
    let set_bg = tex(include_bytes!("bg_set.png"));
    let mut game = world::World::new();
    let font = load_ttf_font_from_bytes(include_bytes!("font.ttf")).unwrap();
    // Кнопки в координатах рисунка (1672x941)
    let buttons = [Rect::new(14.0, 452.0, 438.0, 89.0), Rect::new(17.0, 572.0, 438.0, 89.0), Rect::new(19.0, 702.0, 438.0, 89.0)];
    let (mut screen, mut back) = (Screen::Menu, Screen::Menu);
    let mut st = settings::load();
    let mut ui: Option<SettingsUi> = None;
    let (mut seen, mut hz) = (0, 120u32);

    loop {
        let t0 = Instant::now();
        let (sw, sh) = (screen_width(), screen_height());
        // максимальная частота экрана: по самому высокому FPS за время игры
        seen = seen.max(get_fps());
        if seen >= 55 { hz = [60u32, 90, 120, 144, 165].iter().cloned().find(|h| *h as f32 >= seen as f32 * 0.93).unwrap_or(165); }
        let (sx, sy) = (sw / 1672.0, sh / 941.0);
        let open_settings = |from: Screen, hz: u32, st: &Settings| -> (Screen, Screen, Option<SettingsUi>) {
            (Screen::Settings, from, Some(SettingsUi::new(st, hz)))
        };

        match screen {
            Screen::Menu => {
                clear_background(BLACK);
                draw_texture_ex(&bg, 0.0, 0.0, WHITE, DrawTextureParams { dest_size: Some(vec2(sw, sh)), ..Default::default() });
                let s = sx.min(sy);
                let time = get_time() as f32;
                for i in 0..220 {
                    let x = (i as f32 * 137.3) % sw;
                    let y = (i as f32 * 71.7 + time * sh * (1.1 + (i % 5) as f32 * 0.1)) % sh;
                    draw_line(x, y, x - 4.0 * s, y + 22.0 * s, 1.5 * s, Color::new(0.8, 0.85, 1.0, 0.25));
                }
                let mouse: Vec2 = mouse_position().into();
                let click = is_mouse_button_released(MouseButton::Left);
                for (i, b) in buttons.iter().enumerate() {
                    let r = Rect::new(b.x * sx, b.y * sy, b.w * sx, b.h * sy);
                    if !r.contains(mouse) { continue; }
                    if is_mouse_button_down(MouseButton::Left) { draw_rectangle(r.x, r.y, r.w, r.h, Color::new(1.0, 1.0, 1.0, 0.25)); }
                    if click {
                        match i {
                            0 => screen = Screen::Loading,
                            1 => { let r = open_settings(Screen::Menu, hz, &st); screen = r.0; back = r.1; ui = r.2; }
                            _ => std::process::exit(0),
                        }
                    }
                }
                label("v0.1", &font, sw - 62.0 * s, sh - 31.0 * s, 28.0 * s);
            }
            Screen::Loading => {
                clear_background(BLACK);
                let (iw, ih, s) = (1672.0, 941.0, sx.min(sy));
                let p = game.load(1, &st);
                let c = sx.max(sy);
                draw_texture_ex(&load, (sw - iw * c) / 2.0, (sh - ih * c) / 2.0, WHITE,
                    DrawTextureParams { dest_size: Some(vec2(iw * c, ih * c)), ..Default::default() });
                let (w, h) = (sw * 0.6, sh * 0.05);
                let (x, y) = ((sw - w) / 2.0, sh * 0.93);
                draw_rectangle(x, y, w, h, Color::new(0.0, 0.0, 0.0, 0.5));
                draw_rectangle(x, y, w * p, h, Color::from_rgba(68, 85, 180, 255));
                draw_rectangle_lines(x, y, w, h, 8.0 * s, BLACK);
                label(&format!("{}%", (p * 100.0) as u32), &font, sw / 2.0, y + h / 2.0, h * 0.75);
                if p >= 1.0 { screen = Screen::Game; }
            }
            Screen::Game => match game.frame(&font, &st) {
                Ev::Menu => screen = Screen::Menu,
                Ev::Settings => { let r = open_settings(Screen::Game, hz, &st); screen = r.0; back = r.1; ui = r.2; }
                Ev::None => {}
            },
            Screen::Settings => {
                if let Some(u) = ui.as_mut() {
                    match u.frame(&set_bg, &font) {
                        Act::Apply => { st = u.work.clone(); settings::save(&st); screen = back; }
                        Act::Back => screen = back,
                        Act::None => {}
                    }
                }
            }
        }
        // ограничение FPS из настроек
        let target = 1.0 / st.fps.max(30) as f64;
        let spent = t0.elapsed().as_secs_f64();
        if spent < target { std::thread::sleep(Duration::from_secs_f64(target - spent)); }
        next_frame().await
    }
}
