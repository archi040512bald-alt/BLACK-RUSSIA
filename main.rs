mod cars;
mod world;
use macroquad::prelude::*;

#[derive(PartialEq)]
enum Screen { Menu, Settings, Loading, Game }

fn conf() -> Conf {
    Conf { window_title: "Black Russia".into(), fullscreen: true, ..Default::default() }
}

fn label(text: &str, font: &Font, cx: f32, cy: f32, size: f32) {
    let size = size as u16;
    let d = measure_text(text, Some(font), size, 1.0);
    draw_text_ex(text, cx - d.width / 2.0, cy + d.offset_y / 2.0,
        TextParams { font: Some(font), font_size: size, color: WHITE, ..Default::default() });
}

#[macroquad::main(conf)]
async fn main() {
    let bg = Texture2D::from_file_with_format(include_bytes!("bg.png"), None);
    bg.set_filter(FilterMode::Linear);
    let load = Texture2D::from_file_with_format(include_bytes!("load.png"), None);
    load.set_filter(FilterMode::Linear);
    let mut game = world::World::new();
    let font = load_ttf_font_from_bytes(include_bytes!("font.ttf")).unwrap();
    // Кнопки в координатах рисунка (1672x941)
    let buttons = [
        Rect::new(14.0, 452.0, 438.0, 89.0),
        Rect::new(17.0, 572.0, 438.0, 89.0),
        Rect::new(19.0, 702.0, 438.0, 89.0),
    ];
    let mut screen = Screen::Menu;
    let (mut rain, mut fps) = (true, false);

    loop {
        clear_background(BLACK);
        let (sw, sh) = (screen_width(), screen_height());
        let (iw, ih) = (1672.0, 941.0);
        // Меню растянуто на весь экран, кнопки растягиваются вместе с ним
        let (sx, sy) = (sw / iw, sh / ih);
        draw_texture_ex(&bg, 0.0, 0.0, WHITE,
            DrawTextureParams { dest_size: Some(vec2(sw, sh)), ..Default::default() });
        let s = sx.min(sy);
        let (ox, oy) = ((sw - iw * s) / 2.0, (sh - ih * s) / 2.0);
        let map = |r: Rect| Rect::new(ox + r.x * s, oy + r.y * s, r.w * s, r.h * s);

        if rain && screen != Screen::Game && screen != Screen::Loading {
            let t = get_time() as f32;
            for i in 0..220 {
                let x = (i as f32 * 137.3) % sw;
                let y = (i as f32 * 71.7 + t * sh * (1.1 + (i % 5) as f32 * 0.1)) % sh;
                draw_line(x, y, x - 4.0 * s, y + 22.0 * s, 1.5 * s, Color::new(0.8, 0.85, 1.0, 0.25));
            }
        }

        let mouse: Vec2 = mouse_position().into();
        let click = is_mouse_button_released(MouseButton::Left);

        if screen == Screen::Menu {
            for (i, b) in buttons.iter().enumerate() {
                let r = Rect::new(b.x * sx, b.y * sy, b.w * sx, b.h * sy);
                if !r.contains(mouse) { continue; }
                if is_mouse_button_down(MouseButton::Left) {
                    draw_rectangle(r.x, r.y, r.w, r.h, Color::new(1.0, 1.0, 1.0, 0.25));
                }
                if click {
                    match i {
                        0 => { screen = Screen::Loading; }
                        1 => screen = Screen::Settings,
                        _ => std::process::exit(0),
                    }
                }
            }
            label("v0.1", &font, sw - 62.0 * s, sh - 31.0 * s, 28.0 * s);
        } else if screen == Screen::Loading {
            // настоящая загрузка: строим чанки вокруг машины
            let p = game.load(1);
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
        } else if screen == Screen::Game {
            if game.frame(&font) { screen = Screen::Menu; }
        } else {
            draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.0, 0.7));
            let blue = Color::from_rgba(68, 85, 148, 255);
            let button = |text: &str, y: f32| {
                let r = map(Rect::new(586.0, y, 500.0, 90.0));
                draw_rectangle(r.x, r.y, r.w, r.h, blue);
                draw_rectangle(r.x, r.y, 14.0 * s, r.h, Color::from_rgba(224, 255, 255, 255));
                label(text, &font, r.x + r.w / 2.0, r.y + r.h / 2.0, 44.0 * s);
                click && r.contains(mouse)
            };
            {
                label("Настройки", &font, sw / 2.0, oy + 220.0 * s, 70.0 * s);
                if button(if rain { "Дождь: вкл" } else { "Дождь: выкл" }, 330.0) { rain = !rain; }
                if button(if fps { "FPS: вкл" } else { "FPS: выкл" }, 450.0) { fps = !fps; }
            }
            if button("Назад", 620.0) { screen = Screen::Menu; }
        }
        if fps && screen != Screen::Game {
            label(&format!("FPS {}", get_fps()), &font, ox + 100.0 * s, oy + 40.0 * s, 32.0 * s);
        }
        next_frame().await
    }
}
