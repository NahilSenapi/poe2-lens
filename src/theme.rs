//! Colours, fonts and the hand-drawn pieces that give the windows the look of the game's own: bevelled
//! gold frames, name plates and red gems, on aubergine damask, with pointed arches for navigation.
use crate::settings::Controller;
use eframe::egui::{
    self, Align2, Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Frame, Id, Margin, Mesh, Painter, Pos2, Rect, Response, RichText, Sense, Shape, Stroke,
    TextureHandle, TextureOptions, Ui, pos2, vec2,
};
use std::f32::consts::PI;

/// Behind the arches.
pub const BACKGROUND: Color32 = Color32::from_rgb(13, 8, 16);
/// The page that the open arch leads to.
const PAGE: Color32 = Color32::from_rgb(41, 26, 46);
/// A panel cut into the page.
const SUNKEN: Color32 = Color32::from_rgb(18, 11, 21);
const ROW: Color32 = Color32::from_rgb(54, 37, 58);
const ROW_DARK: Color32 = Color32::from_rgb(25, 16, 29);
const RAISED: Color32 = Color32::from_rgb(52, 35, 55);
/// Dark enough for the blue of mods on it.
const SELECTED: Color32 = Color32::from_rgb(46, 27, 49);
/// The arch of an open window.
const LIT: Color32 = Color32::from_rgb(84, 55, 82);
const GOLD: Color32 = Color32::from_rgb(190, 150, 84);
pub const GOLD_LIT: Color32 = Color32::from_rgb(244, 218, 160);
const GOLD_DIM: Color32 = Color32::from_rgb(98, 73, 48);
const GOLD_DARK: Color32 = Color32::from_rgb(40, 24, 22);
/// Where light hits polished metal.
const GLINT: Color32 = Color32::from_rgb(255, 248, 224);
const BLOOD: Color32 = Color32::from_rgb(112, 20, 24);
const BLOOD_LIT: Color32 = Color32::from_rgb(176, 38, 40);
/// The frames of buttons, paler than the gold of the windows.
const BRONZE: Color32 = Color32::from_rgb(168, 137, 98);
const BRONZE_LIT: Color32 = Color32::from_rgb(236, 206, 154);
/// The light that comes up from the bottom of a button.
const EMBER: Color32 = Color32::from_rgb(76, 36, 74);
const EMBER_LIT: Color32 = Color32::from_rgb(136, 64, 122);
pub const TEXT: Color32 = Color32::from_rgb(238, 228, 210);
pub const MUTED: Color32 = Color32::from_rgb(178, 162, 164);
pub const MOD: Color32 = Color32::from_rgb(142, 142, 255);
pub const PREFIX: Color32 = Color32::from_rgb(236, 128, 112);
pub const SUFFIX: Color32 = Color32::from_rgb(118, 182, 232);
pub const GOOD: Color32 = Color32::from_rgb(126, 200, 128);
pub const ERROR: Color32 = Color32::from_rgb(242, 132, 112);

/// How thick a window's frame is.
const FRAME: f32 = 7.0;

pub fn rarity(rarity: &str) -> Color32 {
    match rarity {
        "Magic" => MOD,
        "Rare" => Color32::from_rgb(255, 255, 119),
        "Unique" => Color32::from_rgb(214, 124, 62),
        "Gem" => Color32::from_rgb(54, 186, 174),
        "Currency" => Color32::from_rgb(190, 178, 135),
        _ => TEXT,
    }
}

fn title_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}

pub fn heading(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(title_font(size))
}

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name("bold".into())))
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    for (name, data) in [
        ("text", include_bytes!("../assets/Alegreya-Medium.ttf").as_slice()),
        ("bold", include_bytes!("../assets/Alegreya-Bold.ttf")),
        ("title", include_bytes!("../assets/AlegreyaSC-Medium.ttf")),
    ] {
        fonts.font_data.insert(name.to_owned(), FontData::from_static(data).into());
        fonts.families.insert(FontFamily::Name(name.into()), vec![name.into(), "text".into()]);
    }
    fonts.families.insert(FontFamily::Proportional, vec!["text".into()]);
    fonts.families.insert(FontFamily::Monospace, vec!["text".into()]);
    ctx.set_fonts(fonts);
    let stone = ctx.load_texture("stone", stone(), TextureOptions::LINEAR_REPEAT);
    ctx.data_mut(|data| data.insert_temp(Id::unique("stone"), stone));
    let wear = ctx.load_texture("wear", wear(), TextureOptions::LINEAR_REPEAT);
    ctx.data_mut(|data| data.insert_temp(Id::unique("wear"), wear));
    let damask = ctx.load_texture("damask", damask(), TextureOptions::LINEAR_REPEAT);
    ctx.data_mut(|data| data.insert_temp(Id::unique("damask"), damask));

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 4.0);
        style.spacing.button_padding = vec2(8.0, 3.0);
        style.animation_time = 0.0;
        for (kind, size) in [
            (egui::TextStyle::Body, 16.0),
            (egui::TextStyle::Button, 16.0),
            (egui::TextStyle::Small, 14.0),
        ] {
            style.text_styles.insert(kind, FontId::proportional(size));
        }
        let visuals = &mut style.visuals;
        visuals.extreme_bg_color = SUNKEN;
        visuals.window_fill = RAISED;
        visuals.window_stroke = Stroke::new(1.0, GOLD_DIM);
        visuals.selection.bg_fill = SELECTED;
        visuals.selection.stroke = Stroke::new(1.0, TEXT);
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.fg_stroke.color = TEXT;
        for (state, fill, edge, text) in [
            (&mut widgets.inactive, SUNKEN, BRONZE, TEXT),
            (&mut widgets.hovered, SUNKEN, BRONZE_LIT, Color32::WHITE),
            (&mut widgets.active, SUNKEN, GOLD_LIT, Color32::WHITE),
            (&mut widgets.open, SUNKEN, BRONZE_LIT, TEXT),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, edge);
            state.fg_stroke = Stroke::new(1.0, text);
            state.corner_radius = CornerRadius::same(2);
            state.expansion = 0.0;
        }
    });
}

/// The same value between 0 and 1 for the same place, without a pattern.
fn random(x: usize, y: usize) -> f32 {
    let mixed = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
    let mixed = (mixed ^ (mixed >> 13)).wrapping_mul(1_274_126_177);
    ((mixed ^ (mixed >> 16)) & 0xff) as f32 / 255.0
}

/// Smooth blotches: random values on a grid of `cell`, blended in between. Repeats after `size`.
fn blotches(x: usize, y: usize, cell: usize, size: usize) -> f32 {
    let (left, top, count) = (x / cell, y / cell, size / cell);
    let part = |v: usize| (v % cell) as f32 / cell as f32;
    let at = |dx, dy| random((left + dx) % count + cell * 97, (top + dy) % count + cell * 31);
    let upper = egui::lerp(at(0, 0)..=at(1, 0), part(x));
    let lower = egui::lerp(at(0, 1)..=at(1, 1), part(x));
    egui::lerp(upper..=lower, part(y))
}

/// Pits, scratches and hairline cracks, lit from the top left, on see-through. Repeats too.
fn wear() -> ColorImage {
    const SIZE: usize = 256;
    let mut height: Vec<f32> = (0..SIZE * SIZE)
        .map(|i| {
            let (x, y) = (i % SIZE, i / SIZE);
            let rough = 0.9 * blotches(x, y, 16, SIZE)
                + 0.6 * blotches(x, y, 4, SIZE)
                + 0.45 * blotches(x, y, 2, SIZE)
                + 0.12 * random(x, y);
            // Cracks run where wide blotches cross their middle value.
            let vein = (0.7 * blotches(x, y, 64, SIZE) + 0.3 * blotches(x, y, 8, SIZE) - 0.5).abs();
            rough - (1.0 - vein / 0.012).max(0.0) * 0.8
        })
        .collect();
    let mut dent = |x: f32, y: f32, depth: f32| {
        let wrap = |v: f32| v.rem_euclid(SIZE as f32) as usize % SIZE;
        height[wrap(y) * SIZE + wrap(x)] -= depth;
    };
    for i in 0..90 {
        let value = |k: usize| random(i + 1000, k + 7);
        let (x, y) = (value(0) * SIZE as f32, value(1) * SIZE as f32);
        let (direction, depth) = (egui::Vec2::angled(value(2) * 1.2 - 0.9), 0.3 + 0.6 * value(3));
        let length = 8.0 + 44.0 * value(4);
        for step in 0..length as usize {
            let along = step as f32;
            // Shallow at both ends.
            let depth = depth * (along / length * PI).sin();
            dent(x + along * direction.x, y + along * direction.y, depth);
        }
    }
    for i in 0..150 {
        let value = |k: usize| random(i + 5000, k + 3);
        let (x, y) = (value(0) * SIZE as f32, value(1) * SIZE as f32);
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            dent(x + dx, y + dy, 0.4 + 0.7 * value(2));
        }
    }
    let at = |x: usize, y: usize| height[(y % SIZE) * SIZE + x % SIZE];
    let pixels = (0..SIZE * SIZE).map(|i| {
        let (x, y) = (i % SIZE, i / SIZE);
        // A slope that faces the light is bright.
        let slope = at(x + 1, y + 1) - at(x + SIZE - 1, y + SIZE - 1);
        let strength = (slope.abs() * 170.0).min(200.0) as u8;
        if slope > 0.0 {
            Color32::from_rgba_unmultiplied(255, 232, 190, strength / 2)
        } else {
            Color32::from_black_alpha(strength)
        }
    });
    ColorImage::new([SIZE, SIZE], pixels.collect())
}

/// Grain for the cloth, light and dark on see-through, made to repeat without a seam.
fn stone() -> ColorImage {
    const SIZE: usize = 128;
    let blotches = |x, y, cell| blotches(x, y, cell, SIZE);
    let pixels = (0..SIZE * SIZE).map(|i| {
        let (x, y) = (i % SIZE, i / SIZE);
        let grain = 0.4 * blotches(x, y, 32) + 0.35 * blotches(x, y, 8) + 0.25 * random(x, y);
        let light = grain - 0.5;
        let strength = (light.abs() * 150.0).min(60.0) as u8;
        if light > 0.0 {
            Color32::from_rgba_unmultiplied(164, 130, 160, strength / 2)
        } else {
            Color32::from_black_alpha(strength)
        }
    });
    ColorImage::new([SIZE, SIZE], pixels.collect())
}

/// One repeat of the woven pattern, in points.
const REPEAT: egui::Vec2 = vec2(104.0, 156.0);

/// How much raised thread there is at a place in the weave, from 0 to 1: rows of pointed ovals,
/// each around a lily, every other row moved by half.
fn thread(x: f32, y: f32) -> f32 {
    let wave = 2.0 * PI / REPEAT.y;
    // 1 within the shape, 0 outside, with a soft edge.
    let cover = |inside: f32| (inside + 0.5).clamp(0.0, 1.0);
    let leaf = |x: f32, y: f32, angle: f32, length: f32, width: f32| {
        let along = (x * angle.sin() - y * angle.cos()) / length;
        let across = (x * angle.cos() + y * angle.sin()).abs();
        if !(0.0..=1.0).contains(&along) {
            return 0.0;
        }
        let half = width * (PI * along.powf(1.3)).sin();
        // A vein is left open along the middle.
        cover(half - across) * cover(across - 0.7)
    };
    let mut most = 0.0_f32;
    for (row, column) in [(0.0, 0.0), (0.5, 0.5)] {
        let near = |v: f32, size: f32| (v / size + 0.5).rem_euclid(1.0) * size - size / 2.0;
        let x = near(x - column * REPEAT.x, REPEAT.x).abs();
        let y = near(y - row * REPEAT.y, REPEAT.y);
        let edge = REPEAT.x / 4.0 * (1.0 + (wave * y).cos());
        let slope = REPEAT.x / 4.0 * wave * (wave * y).sin();
        let inwards = (edge - x) / slope.hypot(1.0);
        most = most.max(cover(1.6 - inwards.abs())).max(cover(0.6 - (inwards - 5.0).abs()));
        // The lily: a spear, a petal that curls over on each side, a band, and three short tails.
        most = most.max(leaf(x, y - 5.0, 0.0, 42.0, 6.5));
        let petal = vec2(x - 14.0, y + 5.0);
        let along = (petal.angle() - PI).rem_euclid(2.0 * PI) / (PI + 1.0);
        if along <= 1.0 {
            let half = 0.8 + 3.0 * (PI * along.powf(0.8)).sin();
            most = most.max(cover(half - (petal.length() - 10.5).abs()));
        }
        most = most.max(cover(1.6 - (y - 7.0).abs()) * cover(10.0 - x));
        most = most.max(leaf(x, y - 10.0, PI, 20.0, 3.6)).max(leaf(x, y - 10.0, 2.3, 15.0, 2.6));
    }
    most
}

/// The weave as light on see-through, at twice its size so that it stays sharp on large screens.
fn damask() -> ColorImage {
    let size = [2 * REPEAT.x as usize, 2 * REPEAT.y as usize];
    let pixels = (0..size[0] * size[1]).map(|i| {
        let (x, y) = (i % size[0], i / size[0]);
        // Threads catch the light unevenly.
        let silk = 0.72 + 0.28 * random(x, y);
        let strength = 255.0 * silk * thread(x as f32 / 2.0, y as f32 / 2.0);
        Color32::from_rgba_unmultiplied(236, 186, 206, strength as u8)
    });
    ColorImage::new(size, pixels.collect())
}

/// A rectangle whose colour runs from `top` to `bottom`.
fn shade(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    blend(painter, rect, [top, top, bottom, bottom]);
}

/// Colours are for the top left, top right, bottom left and bottom right.
fn blend(painter: &Painter, rect: Rect, colors: [Color32; 4]) {
    let corners = [rect.left_top(), rect.right_top(), rect.left_bottom(), rect.right_bottom()];
    let mut mesh = Mesh::default();
    for (corner, color) in corners.into_iter().zip(colors) {
        mesh.colored_vertex(corner, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(mesh);
}

/// `middle` at the centre, running out to `edge` on the left and right.
fn glow(painter: &Painter, rect: Rect, edge: Color32, middle: Color32) {
    let (left, right) = rect.split_left_right_at_x(rect.center().x);
    blend(painter, left, [edge, middle, edge, middle]);
    blend(painter, right, [middle, edge, middle, edge]);
}

/// Fills `rect` with a repeating texture. `offset` is the place in it that comes at `rect`'s corner.
fn tile(ui: &Ui, rect: Rect, name: &str, size: egui::Vec2, offset: egui::Vec2, strength: f32) {
    let Some(texture) = ui.data(|data| data.get_temp::<TextureHandle>(Id::unique(name))) else {
        return;
    };
    let mut mesh = Mesh::with_texture(texture.id());
    let at = |place: egui::Vec2| (place / size).to_pos2();
    let uv = Rect::from_min_max(at(offset), at(offset + rect.size()));
    mesh.add_rect_with_uv(rect, uv, Color32::WHITE.gamma_multiply(strength));
    ui.painter().add(mesh);
}

/// Cloth: the weave, the same to the left and right of the middle, and grain over it.
fn cloth(ui: &Ui, rect: Rect, strength: f32) {
    tile(ui, rect, "damask", REPEAT, vec2(-rect.width() / 2.0, 0.0), strength);
    tile(ui, rect, "stone", vec2(128.0, 128.0), rect.min.to_vec2(), 1.0);
}

/// Wear over a convex shape. The texture is laid from `origin`, so that it moves with its element.
fn worn(painter: &Painter, origin: Pos2, points: &[Pos2], strength: f32) -> Shape {
    let wear = painter.ctx().data(|data| data.get_temp::<TextureHandle>(Id::unique("wear")));
    let Some(wear) = wear else {
        return Shape::Noop;
    };
    let mut mesh = Mesh::with_texture(wear.id());
    let color = Color32::WHITE.gamma_multiply(strength);
    for point in points {
        let uv = ((*point - origin) / 256.0).to_pos2();
        mesh.vertices.push(egui::epaint::Vertex { pos: *point, uv, color });
    }
    for i in 2..points.len() as u32 {
        mesh.add_triangle(0, i - 1, i);
    }
    mesh.into()
}

fn corners(rect: Rect) -> [Pos2; 4] {
    [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()]
}

/// Wear on the four sides of a frame that is `depth` thick.
fn worn_frame(painter: &Painter, rect: Rect, depth: f32, strength: f32) {
    let inner = rect.shrink(depth);
    for side in [
        rect.with_max_y(inner.top()),
        rect.with_min_y(inner.bottom()),
        rect.with_max_x(inner.left()).shrink2(vec2(0.0, depth)),
        rect.with_min_x(inner.right()).shrink2(vec2(0.0, depth)),
    ] {
        painter.add(worn(painter, rect.min, &corners(side), strength));
    }
}

/// Darkness that `rect`'s own edges cast into it: how far it reaches from the top, the other sides.
fn inner_shadow(painter: &Painter, rect: Rect, top: f32, sides: f32, strength: u8) {
    let (dark, clear) = (Color32::from_black_alpha(strength), Color32::TRANSPARENT);
    let faint = Color32::from_black_alpha(strength / 2);
    shade(painter, rect.with_max_y(rect.top() + top), dark, clear);
    shade(painter, rect.with_min_y(rect.bottom() - sides), clear, faint);
    blend(painter, rect.with_max_x(rect.left() + sides), [dark, clear, dark, clear]);
    blend(painter, rect.with_min_x(rect.right() - sides), [clear, dark, clear, dark]);
}

/// The shadow under something that stands off the page.
fn drop_shadow(painter: &Painter, rect: Rect) {
    let color = Color32::from_black_alpha(190);
    let shadow = egui::Shadow { offset: [0, 5], blur: 12, spread: 0, color };
    painter.add(shadow.as_shape(rect.shrink2(vec2(8.0, 0.0)), CornerRadius::same(6)));
}

/// A round picture in a gold ring. Shows its middle, where the class portraits have their figure.
pub fn medallion(ui: &mut Ui, picture: &egui::TextureHandle) {
    const RADIUS: f32 = 56.0;
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(2.0 * RADIUS + 10.0), Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let round = Rect::from_center_size(center, egui::Vec2::splat(2.0 * RADIUS));
    let color = Color32::from_black_alpha(190);
    let shadow = egui::Shadow { offset: [0, 5], blur: 12, spread: 0, color };
    painter.add(shadow.as_shape(round, CornerRadius::same(RADIUS as u8)));
    let part = Rect::from_center_size(pos2(0.5, 0.4), egui::Vec2::splat(0.6));
    egui::Image::new(picture).uv(part).corner_radius(RADIUS as u8).paint_at(ui, round);
    let ring = |radius: f32| -> Vec<Pos2> {
        let turn = |i: u8| std::f32::consts::TAU * f32::from(i) / 64.0;
        (0..64).map(|i| center + radius * egui::Vec2::angled(turn(i))).collect()
    };
    wire(painter, &ring(RADIUS), 3.0, GOLD, true);
    painter.circle_stroke(center, RADIUS - 4.0, Stroke::new(1.0, GOLD_DIM));
    gem(painter, center + vec2(0.0, RADIUS), 5.0);
}

/// The shine of a polished, slightly rounded face: a bright upper part that stops sharply, a dark
/// lower one, and a little light coming back from below.
fn gloss(painter: &Painter, rect: Rect, strength: u8) {
    let light = |part: u8| Color32::from_rgba_unmultiplied(255, 240, 210, part);
    let edge = rect.top() + rect.height() * 0.46;
    shade(painter, rect.with_max_y(edge), light(strength), light(strength / 4));
    let lower = rect.with_min_y(edge);
    let turn = lower.top() + lower.height() * 0.7;
    let dark = Color32::from_black_alpha(120);
    shade(painter, lower.with_max_y(turn), Color32::from_black_alpha(40), dark);
    shade(painter, lower.with_min_y(turn), dark, Color32::from_black_alpha(50));
}

/// Fills a convex shape with a colour that runs from `top` to `bottom`.
fn fill(painter: &Painter, points: &[Pos2], top: Color32, bottom: Color32) {
    let bounds = Rect::from_points(points);
    let color = |point: Pos2| {
        top.lerp_to_gamma(bottom, (point.y - bounds.top()) / bounds.height().max(1.0))
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(bounds.center(), color(bounds.center()));
    for point in points {
        mesh.colored_vertex(*point, color(*point));
    }
    let count = points.len() as u32;
    for i in 0..count {
        mesh.add_triangle(0, i + 1, (i + 1) % count + 1);
    }
    painter.add(mesh);
}

/// A rounded gold wire: its shadow, its dark sides, its body, and the light along the top.
fn wire(painter: &Painter, points: &[Pos2], width: f32, body: Color32, closed: bool) {
    let line = |down: f32, width: f32, color: Color32| {
        let points = points.iter().map(|point| *point + vec2(0.0, down)).collect();
        let stroke = Stroke::new(width, color);
        painter.add(if closed {
            Shape::closed_line(points, stroke)
        } else {
            Shape::line(points, stroke)
        });
    };
    line(2.2, width + 1.5, Color32::from_black_alpha(150));
    line(0.0, width + 1.6, GOLD_DARK);
    line(0.0, width, body);
    line(-0.35 * width, width * 0.35, body.lerp_to_gamma(GLINT, 0.65));
}

/// A raised metal or stone rim just inside `rect`, `depth` thick: lit from above, dark below.
fn rim(painter: &Painter, rect: Rect, depth: f32, lit: Color32, dark: Color32) {
    let inner = rect.shrink(depth);
    let (a, b, c, d) = (rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom());
    let (e, f, g, h) =
        (inner.left_top(), inner.right_top(), inner.right_bottom(), inner.left_bottom());
    let middle = lit.lerp_to_gamma(dark, 0.5);
    for (points, color) in
        [([a, b, f, e], lit), ([d, c, g, h], dark), ([a, e, h, d], middle), ([b, f, g, c], middle)]
    {
        painter.add(Shape::convex_polygon(points.to_vec(), color, Stroke::NONE));
    }
}

/// A red stone in a gold setting.
fn gem(painter: &Painter, center: Pos2, radius: f32) {
    // Its own light on the metal around it.
    for (reach, strength) in [(2.6, 16), (2.0, 22), (1.5, 34)] {
        let light = Color32::from_rgba_unmultiplied(255, 60, 40, strength);
        painter.circle_filled(center, radius * reach, light);
    }
    painter.circle_filled(center + vec2(0.0, 1.8), radius + 2.0, Color32::from_black_alpha(170));
    painter.circle_filled(center, radius + 1.6, GOLD_DARK);
    painter.circle_stroke(center, radius + 0.9, Stroke::new(1.3, GOLD));
    painter.circle_stroke(center - vec2(0.0, 0.5), radius + 1.0, Stroke::new(0.6, GLINT));
    painter.circle_filled(center, radius, Color32::from_rgb(70, 8, 12));
    // Light enters from the top left and leaves at the bottom right.
    let toward = vec2(radius, radius) * 0.2;
    painter.circle_filled(center + toward * 0.6, radius * 0.74, BLOOD_LIT);
    painter.circle_filled(center + toward * 1.4, radius * 0.42, Color32::from_rgb(236, 84, 66));
    painter.circle_filled(center - toward * 1.7, radius * 0.27, Color32::from_rgb(255, 236, 228));
}

/// The gold frame around a whole window. Call it last, so that nothing covers it.
pub fn window_frame(ui: &Ui, window: Rect) {
    let painter = ui.painter();
    let inner = window.shrink(FRAME);
    inner_shadow(painter, inner, 14.0, 12.0, 150);
    // Rounded metal: each side is brightest along its middle, and darker where light cannot reach.
    let dark = GOLD_DARK;
    let half = FRAME / 2.0;
    let sides = [
        (window.with_max_y(inner.top()), true, GOLD_LIT),
        (window.with_min_y(inner.bottom()), true, GOLD),
        (window.with_max_x(inner.left()), false, GOLD),
        (window.with_min_x(inner.right()), false, GOLD),
    ];
    for (side, level, lit) in sides {
        if level {
            shade(painter, side.with_max_y(side.top() + half), dark, lit);
            shade(painter, side.with_min_y(side.top() + half), lit, dark);
        } else {
            blend(painter, side.with_max_x(side.left() + half), [dark, lit, dark, lit]);
            blend(painter, side.with_min_x(side.left() + half), [lit, dark, lit, dark]);
        }
    }
    // Glints where the metal catches the torch.
    for (at, reach) in [(0.24, 90.0), (0.7, 60.0)] {
        let x = window.left() + window.width() * at;
        let top =
            Rect::from_x_y_ranges(x - reach..=x + reach, window.top() + 1.0..=inner.top() - 1.0);
        glow(painter, top, Color32::TRANSPARENT, GLINT);
        let bottom = Rect::from_x_y_ranges(
            x - reach..=x + reach,
            inner.bottom() + 1.0..=window.bottom() - 2.0,
        );
        glow(painter, bottom, Color32::TRANSPARENT, GOLD_LIT);
    }
    worn_frame(painter, window, FRAME, 0.45);
    let groove = Stroke::new(1.0, Color32::BLACK);
    painter.rect_stroke(window, 0.0, groove, egui::StrokeKind::Inside);
    painter.rect_stroke(inner, 0.0, groove, egui::StrokeKind::Inside);
    // A quarter plate with a gem in every corner.
    const PLATE: f32 = 20.0;
    for (corner, right, down) in [
        (window.left_top(), 1.0, 1.0),
        (window.right_top(), -1.0, 1.0),
        (window.left_bottom(), 1.0, -1.0),
        (window.right_bottom(), -1.0, -1.0),
    ] {
        let at = |x: f32, y: f32| corner + vec2(x * right, y * down);
        let plate = [
            at(0.0, 0.0),
            at(PLATE + 5.0, 0.0),
            at(PLATE, FRAME + 1.0),
            at(FRAME + 6.0, FRAME + 6.0),
            at(FRAME + 1.0, PLATE),
            at(0.0, PLATE + 5.0),
        ];
        // Not convex, so in two halves. The lower layer is their shadow.
        for (drop, colors) in [(2.5, [Color32::from_black_alpha(170); 2]), (0.0, [GOLD_DIM, dark])]
        {
            for (half, color) in [[0, 1, 2, 3], [0, 3, 4, 5]].into_iter().zip(colors) {
                let points = half.map(|i: usize| plate[i] + vec2(0.0, drop)).to_vec();
                let wear = worn(painter, corner, &points, if drop > 0.0 { 0.0 } else { 0.9 });
                painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
                painter.add(wear);
            }
        }
        wire(painter, &plate[1..], 1.6, GOLD, false);
        gem(painter, at(8.0, 8.0), 3.8);
    }
}

/// A panel cut into the page, with a carved rim.
pub fn section(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    const RIM: f32 = 3.0;
    // Drawn once the size is known, but below the content.
    let below = ui.painter().add(Shape::Noop);
    let shown = Frame::new().inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    let (rect, painter) = (shown.response.rect, ui.painter());
    let floor = Shape::rect_filled(rect, 0.0, SUNKEN);
    let wear = worn(painter, rect.min, &corners(rect), 0.15);
    painter.set(below, Shape::Vec(vec![floor, wear]));
    rim(painter, rect, RIM, Color32::from_rgb(92, 70, 72), Color32::from_rgb(32, 21, 33));
    worn_frame(painter, rect, RIM, 1.0);
    let hole = rect.shrink(RIM);
    inner_shadow(painter, hole, 12.0, 8.0, 190);
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Outside);
    // The far edge of the cut catches the light.
    let lip = Stroke::new(1.0, Color32::from_rgb(142, 112, 84));
    painter.hline(hole.x_range(), hole.bottom(), lip);
    for (corner, right, down) in [
        (rect.left_top(), 1.0, 1.0),
        (rect.right_top(), -1.0, 1.0),
        (rect.left_bottom(), 1.0, -1.0),
        (rect.right_bottom(), -1.0, -1.0),
    ] {
        let at = |x: f32, y: f32| corner + vec2(x * right, y * down);
        wire(painter, &[at(14.0, 1.0), at(1.0, 1.0), at(1.0, 14.0)], 2.2, GOLD, false);
    }
}

/// A gold line that runs out to both sides, with a gem in the middle.
pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 15.0), Sense::hover());
    let line = Rect::from_center_size(rect.center(), vec2(rect.width() * 0.8, 1.2));
    for (down, color) in [(1.4, Color32::BLACK), (0.0, GOLD), (-0.9, GLINT.gamma_multiply(0.7))] {
        glow(ui.painter(), line.translate(vec2(0.0, down)), Color32::TRANSPARENT, color);
    }
    gem(ui.painter(), rect.center(), 3.0);
}

/// `rect` with its left and right sides drawn out to a point.
fn pointed(rect: Rect) -> Vec<Pos2> {
    let tip = rect.height().min(36.0) * 0.4;
    vec![
        rect.left_center(),
        pos2(rect.left() + tip, rect.top()),
        pos2(rect.right() - tip, rect.top()),
        rect.right_center(),
        pos2(rect.right() - tip, rect.bottom()),
        pos2(rect.left() + tip, rect.bottom()),
    ]
}

/// Gold scrollwork from `start` towards `end`: a wave with a curl in every bend, fading out.
fn scrollwork(painter: &Painter, start: Pos2, end: f32) {
    const RADIUS: f32 = 7.5;
    const MOST: usize = 5;
    let toward = (end - start.x).signum();
    let count = (((end - start.x).abs() / (2.0 * RADIUS)) as usize).min(MOST);
    for i in 0..count {
        let center = start + vec2(toward * RADIUS * (2 * i + 1) as f32, 0.0);
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let at = |angle: f32, radius: f32| {
            center + vec2(-toward * angle.cos(), side * angle.sin()) * radius
        };
        let bend = (0..=12).map(|step| at(step as f32 / 12.0 * PI, RADIUS));
        // Goes on from the end of the bend, inwards.
        let curl = (1..=22).map(|step| {
            let part = step as f32 / 22.0;
            at(PI + part * 2.6 * PI, RADIUS * (1.0 - 0.8 * part))
        });
        let line: Vec<_> = bend.chain(curl).collect();
        let shadow = line.iter().map(|point| *point + vec2(0.0, 1.5)).collect();
        painter.add(Shape::line(shadow, Stroke::new(1.6, Color32::from_black_alpha(170))));
        let strength = 1.0 - 0.6 * i as f32 / MOST as f32;
        let gold = GOLD_LIT.gamma_multiply(strength);
        painter.add(Shape::line(line, Stroke::new(1.5, gold)));
        painter.circle_filled(at(0.0, 0.0), 1.3, gold);
    }
}

/// The plate that carries the page's title, or an item's name with its base type below.
pub fn title(ui: &mut Ui, lines: &[&str], color: Color32) {
    const CAP: f32 = 30.0;
    let width = ui.available_width();
    let font = |i: usize| title_font(if i == 0 { 26.0 } else { 19.0 });
    let galleys: Vec<_> = lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            ui.painter().layout((*line).to_owned(), font(i), color, width - 2.0 * CAP - 16.0)
        })
        .collect();
    let height = galleys.iter().map(|galley| galley.size().y).sum::<f32>() + 20.0;
    // Room for the crest.
    ui.add_space(8.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let edge = Color32::from_rgb(20, 10, 21);
    // Plain titles glow like wine, items in the colour of their rarity.
    let glow_color = if color == TEXT { Color32::from_rgb(176, 32, 62) } else { color };
    drop_shadow(painter, rect);
    painter.add(Shape::convex_polygon(pointed(rect), edge, Stroke::NONE));
    let face = rect.shrink2(vec2(15.0, 2.0));
    glow(painter, face, edge, edge.lerp_to_gamma(glow_color, 0.42));

    // Tracery cut into the metal: arches that overlap by half, like a church window's.
    let carved = painter.with_clip_rect(face.intersect(ui.clip_rect()));
    let half = 11.0;
    let count = (face.width() / half) as i32 / 2 + 1;
    for i in -count..=count {
        let left = center.x + half * i as f32 - half;
        let bay = Rect::from_x_y_ranges(left..=left + 2.0 * half, rect.top() + 7.0..=rect.bottom());
        let line = arch(bay, 20.0);
        let light = line.iter().map(|point| *point + vec2(0.0, 1.0)).collect();
        let shine = glow_color.lerp_to_gamma(GOLD_LIT, 0.5).gamma_multiply(0.14);
        carved.add(Shape::line(light, Stroke::new(1.0, shine)));
        carved.add(Shape::line(line, Stroke::new(1.0, Color32::from_black_alpha(110))));
    }
    gloss(painter, face, 46);
    painter.add(worn(painter, rect.min, &pointed(rect), 0.25));

    wire(painter, &pointed(rect), 2.6, GOLD, true);
    let inner = rect.shrink2(vec2(6.0, 4.0));
    painter.add(Shape::closed_line(pointed(inner), Stroke::new(1.0, GOLD_DIM)));

    let widest = galleys.iter().map(|galley| galley.size().x).fold(0.0, f32::max);
    for (tip, inward) in [(rect.left(), 1.0), (rect.right(), -1.0)] {
        let at = |x: f32, y: f32| pos2(tip + inward * x, center.y + y);
        let reach = rect.height() / 2.0;
        // The end piece: a gold arrowhead that points at the name.
        for (up, metal) in [(-1.0, GOLD), (1.0, GOLD_DIM)] {
            let wing = vec![at(-3.0, 0.0), at(13.0, up * reach * 0.62), at(CAP - 4.0, 0.0)];
            let (top, bottom) = if up < 0.0 { (GLINT, metal) } else { (metal, GOLD_DARK) };
            fill(painter, &wing, top, bottom);
            painter.add(worn(painter, rect.min, &wing, 0.9));
        }
        let outline = vec![
            at(-3.0, 0.0),
            at(13.0, -reach * 0.62),
            at(CAP - 4.0, 0.0),
            at(13.0, reach * 0.62),
        ];
        wire(painter, &outline, 1.2, GOLD, true);
        gem(painter, at(11.0, 0.0), 5.0);
        scrollwork(painter, at(CAP - 4.0, 0.0), center.x - inward * (widest / 2.0 + 10.0));
    }
    // The crest, a small arch that breaks the upper edge.
    let crest = Rect::from_center_size(pos2(center.x, rect.top() - 0.5), vec2(26.0, 11.0));
    fill(painter, &arch(crest, 8.0), GOLD_LIT, GOLD_DARK);
    wire(painter, &arch(crest, 8.0), 1.4, GOLD, true);
    gem(painter, crest.center() + vec2(0.0, 1.0), 2.8);

    let mut y = rect.top() + 11.0;
    for galley in galleys {
        let size = galley.size();
        let at = pos2(center.x - size.x / 2.0, y);
        for shadow in [vec2(1.0, 1.5), vec2(-1.0, 1.0), vec2(0.0, 2.5)] {
            let dark = Color32::from_black_alpha(190);
            painter.galley_with_override_text_color(at + shadow, galley.clone(), dark);
        }
        painter.galley(at, galley, color);
        y += size.y;
    }
    ui.add_space(5.0);
}

/// A gem that is set when on, with its label. Returns true when clicked.
pub fn gem_toggle(ui: &mut Ui, on: bool, label: &str) -> bool {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(16.0), TEXT);
    let size = vec2(galley.size().x + 24.0, galley.size().y + 6.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let color = if response.hovered() { Color32::WHITE } else { TEXT };
    let center = pos2(rect.left() + 8.0, rect.center().y);
    let ring = if response.hovered() { GOLD_LIT } else { GOLD };
    let painter = ui.painter();
    painter.circle_filled(center + vec2(0.0, 1.0), 8.4, Color32::from_rgb(92, 78, 54));
    painter.circle_filled(center, 8.0, GOLD_DARK);
    painter.circle(center, 6.8, Color32::BLACK, Stroke::new(1.5, ring));
    painter.circle_filled(center + vec2(0.0, 1.2), 5.2, Color32::from_rgb(32, 29, 26));
    if on {
        gem(ui.painter(), center, 4.5);
    }
    ui.painter().galley(pos2(rect.left() + 20.0, rect.top() + 3.0), galley, color);
    response.clicked()
}

/// Gives one of egui's flat buttons or menus the glow and inner line of `slab`, by light on top.
pub fn polish(ui: &Ui, response: &Response) {
    let (rect, painter) = (response.rect.shrink(1.0), ui.painter());
    let hot = response.hovered() || response.has_focus();
    let ember = if hot { EMBER_LIT } else { EMBER };
    // Added to what is there, so that the text stays bright.
    let light = ember.gamma_multiply(0.4).additive();
    shade(painter, rect.with_min_y(rect.center().y), Color32::TRANSPARENT, light);
    // Faint, as it also covers the text.
    painter.add(worn(painter, rect.min, &corners(rect), 0.4));
    let line = Stroke::new(1.0, Color32::from_black_alpha(150));
    painter.rect_stroke(rect, 1.0, line, egui::StrokeKind::Inside);
    let lip = Stroke::new(1.0, Color32::from_black_alpha(170));
    painter.hline(rect.x_range(), response.rect.bottom() + 0.5, lip);
}

/// The outline of `rect` with a small square cut out of each corner.
fn notched(rect: Rect, cut: f32) -> Vec<Pos2> {
    let (outer, inner) = (rect, rect.shrink(cut));
    vec![
        pos2(inner.left(), outer.top()),
        pos2(inner.right(), outer.top()),
        inner.right_top(),
        pos2(outer.right(), inner.top()),
        pos2(outer.right(), inner.bottom()),
        inner.right_bottom(),
        pos2(inner.right(), outer.bottom()),
        pos2(inner.left(), outer.bottom()),
        inner.left_bottom(),
        pos2(outer.left(), inner.bottom()),
        pos2(outer.left(), inner.top()),
        inner.left_top(),
    ]
}

/// The body of a button: dark enamel lit from below by `ember`, in a double bronze frame.
fn slab(painter: &Painter, rect: Rect, ember: Color32, edge: Color32, pressed: bool) {
    const CUT: f32 = 3.0;
    let rect = rect.shrink(1.5);
    drop_shadow(painter, rect);
    for part in [vec2(CUT, 0.0), vec2(0.0, CUT)] {
        painter.rect_filled(rect.shrink2(part), 0.0, Color32::from_rgb(10, 6, 12));
    }
    let face = rect.shrink(CUT + 0.5);
    let dark = Color32::from_rgb(23, 14, 25);
    let turn = face.top() + face.height() * 0.4;
    let (upper, lower) = if pressed { (Color32::BLACK, ember) } else { (dark, dark) };
    shade(painter, face.with_max_y(turn), upper, lower.lerp_to_gamma(dark, 0.6));
    shade(painter, face.with_min_y(turn), lower.lerp_to_gamma(dark, 0.6), ember);
    // The light is strongest in the middle of the lower edge.
    let shine = ember.lerp_to_gamma(GLINT, 0.35).gamma_multiply(0.8);
    glow(painter, face.with_min_y(face.bottom() - 1.5), Color32::TRANSPARENT, shine);
    let inner = Stroke::new(1.0, edge.lerp_to_gamma(Color32::BLACK, 0.55));
    painter.rect_stroke(face, 0.0, inner, egui::StrokeKind::Outside);
    wire(painter, &notched(rect, CUT), 1.3, edge, true);
    painter.add(worn(painter, rect.min, &corners(rect), 0.5));
}

/// Tells screen readers what a hand-drawn button is.
fn name_button(response: &Response, enabled: bool, label: &str) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
}

pub fn key(ui: &mut Ui, label: &str) -> Response {
    const PADDING: egui::Vec2 = vec2(11.0, 5.0);
    let font = FontId::new(16.0, FontFamily::Name("bold".into()));
    let width = ui.available_width() - 2.0 * PADDING.x;
    let galley = ui.painter().layout(label.to_owned(), font, TEXT, width);
    let (rect, response) = ui.allocate_exact_size(galley.size() + 2.0 * PADDING, Sense::click());
    name_button(&response, true, label);
    let (ember, edge, color) = if response.hovered() || response.has_focus() {
        (EMBER_LIT, BRONZE_LIT, Color32::WHITE)
    } else {
        (EMBER, BRONZE, TEXT)
    };
    let (painter, pressed) = (ui.painter(), response.is_pointer_button_down_on());
    slab(painter, rect, ember, edge, pressed);
    let at = rect.min + PADDING + vec2(0.0, if pressed { 1.0 } else { 0.0 });
    let shadow = Color32::from_black_alpha(220);
    painter.galley_with_override_text_color(at + vec2(0.0, 1.5), galley.clone(), shadow);
    painter.galley_with_override_text_color(at, galley, color);
    response
}

/// A round red button with a cross, in a bronze ring.
pub fn close(ui: &mut Ui) -> Response {
    const RADIUS: f32 = 9.5;
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(24.0), Sense::click());
    name_button(&response, true, "Close");
    let hot = response.hovered() || response.has_focus();
    let pressed = response.is_pointer_button_down_on();
    let (center, painter) = (rect.center(), ui.painter());
    painter.circle_filled(center + vec2(0.0, 1.8), RADIUS + 1.5, Color32::from_black_alpha(180));
    painter.circle_filled(center, RADIUS + 1.5, GOLD_DARK);
    let round = |radius: f32| -> Vec<Pos2> {
        (0..24).map(|i| center + radius * egui::Vec2::angled(i as f32 / 12.0 * PI)).collect()
    };
    let (top, bottom) = match (pressed, hot) {
        (true, _) => (Color32::from_rgb(40, 6, 6), BLOOD),
        (false, true) => (BLOOD, Color32::from_rgb(222, 66, 36)),
        (false, false) => (Color32::from_rgb(62, 9, 10), Color32::from_rgb(158, 34, 22)),
    };
    fill(painter, &round(RADIUS - 1.0), top, bottom);
    let ring = if hot { GOLD_LIT } else { GOLD };
    painter.circle_stroke(center, RADIUS, Stroke::new(1.5, ring));
    painter.add(worn(painter, rect.min, &round(RADIUS + 1.0), 0.8));
    let shine = round(RADIUS + 0.4)[14..=22].to_vec();
    painter.add(Shape::line(shine, Stroke::new(0.8, GLINT)));
    for (down, width, color) in [(1.0, 2.6, Color32::from_black_alpha(190)), (0.0, 1.8, TEXT)] {
        for slope in [-1.0, 1.0] {
            let (middle, arm) = (center + vec2(0.0, down), vec2(3.4, 3.4 * slope));
            painter.line_segment([middle - arm, middle + arm], Stroke::new(width, color));
        }
    }
    response
}

/// A heading with its shadow.
fn raised_text(painter: &Painter, at: Pos2, align: Align2, text: &str, size: f32, color: Color32) {
    for shadow in [vec2(1.0, 1.6), vec2(0.0, 2.4)] {
        painter.text(at + shadow, align, text, title_font(size), Color32::from_black_alpha(190));
    }
    painter.text(at, align, text, title_font(size), color);
}

/// The page's most important number, in gold.
pub fn figure(ui: &mut Ui, text: impl Into<String>) {
    let font = FontId::new(30.0, FontFamily::Name("bold".into()));
    let galley = ui.painter().layout_no_wrap(text.into(), font, GOLD_LIT);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    emboss(ui.painter(), rect.min, galley);
}

/// Letters of gold.
fn emboss(painter: &Painter, at: Pos2, galley: std::sync::Arc<egui::Galley>) {
    for (shift, color) in [
        (vec2(0.0, 3.0), Color32::from_black_alpha(200)),
        (vec2(0.0, 1.4), GOLD_DIM),
        (vec2(0.0, -0.7), GLINT),
        (vec2(0.0, 0.0), GOLD_LIT),
    ] {
        painter.galley_with_override_text_color(at + shift, galley.clone(), color);
    }
}

/// The answer of a price check, on a plate of its own as wide as the window.
pub fn price(ui: &mut Ui, text: &str) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 58.0), Sense::hover());
    let (face, painter) = (rect.shrink2(vec2(4.0, 5.0)), ui.painter());
    drop_shadow(painter, face);
    let edge = Color32::from_rgb(20, 10, 21);
    glow(painter, face, edge, Color32::from_rgb(112, 24, 46));
    wire(painter, &corners(face), 2.2, GOLD, true);
    let layout = |size: f32| {
        let font = FontId::new(size, FontFamily::Name("bold".into()));
        painter.layout_no_wrap(text.to_owned(), font, GOLD_LIT)
    };
    let mut galley = layout(38.0);
    let room = face.width() - 20.0;
    if galley.size().x > room {
        galley = layout(38.0 * room / galley.size().x);
    }
    emboss(painter, face.center() - galley.size() / 2.0, galley);
}

/// Not a button: the right stick, moved up and down.
pub const STICK_MOVES: u16 = 0x0400;

/// A controller button, numbered as in `settings::BUTTONS`. Of the D-pad several can be lit.
pub fn button_icon(ui: &mut Ui, button: u16, controller: Controller) {
    const RADIUS: f32 = 10.0;
    let wide = matches!(button, 0x0100 | 0x0200);
    let size = vec2(if wide { 30.0 } else { 24.0 }, 24.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if button == 0 {
        return;
    }
    let (painter, center) = (ui.painter(), rect.center());
    let playstation = controller == Controller::PlayStation;
    let at = |x: f32, y: f32| center + vec2(x, y);
    let ink = |color: Color32| Stroke::new(1.8, color);
    let write = |text: &str, size: f32, color: Color32| {
        let font = FontId::new(size, FontFamily::Name("bold".into()));
        painter.text(at(0.0, 0.5), Align2::CENTER_CENTER, text, font, color);
    };
    // A domed cap in a bronze ring.
    let cap = |radius: f32| {
        painter.circle_filled(at(0.0, 1.5), radius + 1.0, Color32::from_black_alpha(170));
        painter.circle_filled(center, radius, Color32::from_rgb(20, 16, 15));
        let dome: Vec<_> = (0..20)
            .map(|i| center + (radius - 1.0) * egui::Vec2::angled(i as f32 / 10.0 * PI))
            .collect();
        fill(painter, &dome, Color32::from_rgb(66, 58, 50), Color32::from_rgb(20, 16, 15));
        painter.circle_stroke(center, radius, Stroke::new(1.3, BRONZE));
    };
    let triangle = |tip: Pos2, half: egui::Vec2, color: Color32| {
        let base = tip - 1.3 * half.rot90();
        painter.add(Shape::convex_polygon(
            vec![tip, base - half, base + half],
            color,
            Stroke::NONE,
        ));
    };
    match button {
        0x1000 | 0x2000 | 0x4000 | 0x8000 => {
            cap(RADIUS);
            let (green, red) = (Color32::from_rgb(130, 204, 112), Color32::from_rgb(238, 104, 88));
            let blue = Color32::from_rgb(120, 170, 240);
            match (button, playstation) {
                (0x1000, false) => write("A", 15.0, green),
                (0x2000, false) => write("B", 15.0, red),
                (0x4000, false) => write("X", 15.0, blue),
                (_, false) => write("Y", 15.0, Color32::from_rgb(240, 200, 84)),
                (0x1000, true) => {
                    painter.line_segment([at(-4.0, -4.0), at(4.0, 4.0)], ink(blue));
                    painter.line_segment([at(-4.0, 4.0), at(4.0, -4.0)], ink(blue));
                }
                (0x2000, true) => {
                    painter.circle_stroke(center, 4.6, ink(red));
                }
                (0x4000, true) => {
                    let square = Rect::from_center_size(center, egui::Vec2::splat(8.0));
                    let pink = ink(Color32::from_rgb(232, 140, 190));
                    painter.rect_stroke(square, 0.0, pink, egui::StrokeKind::Middle);
                }
                (_, true) => {
                    let corners = vec![at(0.0, -5.2), at(5.0, 3.4), at(-5.0, 3.4)];
                    painter.add(Shape::closed_line(corners, ink(green)));
                }
            }
        }
        0x0100 | 0x0200 => {
            let body = rect.shrink2(vec2(1.0, 4.0));
            painter.rect_filled(
                body.translate(vec2(0.0, 1.5)),
                5.0,
                Color32::from_black_alpha(170),
            );
            painter.rect_filled(body, 5.0, Color32::from_rgb(38, 32, 28));
            painter.rect_stroke(body, 5.0, Stroke::new(1.3, BRONZE), egui::StrokeKind::Inside);
            let name = match (button, playstation) {
                (0x0100, false) => "LB",
                (0x0200, false) => "RB",
                (0x0100, true) => "L1",
                _ => "R1",
            };
            write(name, 13.0, TEXT);
        }
        0x0040 | 0x0080 | STICK_MOVES => {
            let moves = button == STICK_MOVES;
            let radius = if moves { 6.5 } else { RADIUS };
            cap(radius);
            if moves {
                for side in [-1.0, 1.0] {
                    triangle(at(0.0, 11.5 * side), vec2(-3.5 * side, 0.0), GOLD_LIT);
                }
            } else {
                painter.circle_stroke(center, radius - 2.8, Stroke::new(1.0, GOLD_DIM));
            }
            write(if button == 0x0040 { "L" } else { "R" }, if moves { 11.0 } else { 13.0 }, TEXT);
        }
        0x0010 => {
            cap(RADIUS);
            for y in [-3.5, 0.0, 3.5] {
                painter.line_segment([at(-4.5, y), at(4.5, y)], Stroke::new(1.5, TEXT));
            }
        }
        0x0020 if playstation => {
            cap(RADIUS);
            // Three rays.
            for (x, tilt) in [(-3.0, -2.0), (0.0, 0.0), (3.0, 2.0)] {
                painter.line_segment([at(x, 3.0), at(x + tilt, -4.0)], Stroke::new(1.5, TEXT));
            }
        }
        0x0020 => {
            cap(RADIUS);
            for (x, y) in [(-1.5, -1.5), (1.8, 1.8)] {
                let square = Rect::from_center_size(at(x, y), vec2(7.0, 6.0));
                painter.rect_filled(square, 0.0, Color32::from_rgb(34, 28, 25));
                let line = Stroke::new(1.3, TEXT);
                painter.rect_stroke(square, 0.0, line, egui::StrokeKind::Middle);
            }
        }
        _ => {
            const HALF: f32 = 3.4;
            let across = Rect::from_center_size(center, vec2(2.0 * RADIUS, 2.0 * HALF));
            let upright = Rect::from_center_size(center, vec2(2.0 * HALF, 2.0 * RADIUS));
            for (grow, color) in [(1.2, BRONZE), (0.0, Color32::from_rgb(32, 27, 24))] {
                painter.rect_filled(across.expand(grow), 1.0, color);
                painter.rect_filled(upright.expand(grow), 1.0, color);
            }
            for (bit, tip, half) in [
                (0x1, at(0.0, -9.0), vec2(2.8, 0.0)),
                (0x2, at(0.0, 9.0), vec2(-2.8, 0.0)),
                (0x4, at(-9.0, 0.0), vec2(0.0, -2.8)),
                (0x8, at(9.0, 0.0), vec2(0.0, 2.8)),
            ] {
                let lit = button & bit != 0;
                triangle(tip, half, if lit { GOLD_LIT } else { GOLD_DARK });
            }
        }
    }
}

pub struct Bar<'a> {
    pub name: &'a str,
    pub value: f32,
    /// Shown above the highest bar only.
    pub label: String,
    /// Shown while the mouse is over it.
    pub details: String,
}

/// A bar chart that starts at zero.
pub fn bars(ui: &mut Ui, bars: &[Bar]) {
    let size = vec2(ui.available_width(), 128.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    // Room for the label above and the names below.
    let plot = Rect::from_min_max(rect.min + vec2(0.0, 22.0), rect.max - vec2(0.0, 22.0));
    let highest = bars.iter().map(|bar| bar.value).fold(0.0, f32::max);
    let first_highest = bars.iter().position(|bar| bar.value == highest && highest > 0.0);
    let slot = plot.width() / bars.len().max(1) as f32;
    let small = FontId::proportional(14.0);
    for (i, bar) in bars.iter().enumerate() {
        let left = plot.left() + slot * i as f32;
        let area = Rect::from_x_y_ranges(left..=left + slot, rect.y_range());
        let response = ui.interact(area, ui.scope_id().with(("bar", i)), Sense::hover());
        let (hot, painter) = (response.hovered(), ui.painter());
        let x = area.center().x;
        if bar.value > 0.0 {
            let height = (plot.height() * bar.value / highest).max(3.0);
            let width = (slot - 6.0).min(24.0);
            let body =
                Rect::from_center_size(pos2(x, plot.bottom() - height / 2.0), vec2(width, height));
            let gold = if hot { GOLD_LIT } else { GOLD };
            shade(painter, body, gold, gold.lerp_to_gamma(GOLD_DARK, 0.45));
            painter.add(worn(painter, body.min, &corners(body), 0.8));
            painter.hline(body.x_range(), body.top() + 0.5, Stroke::new(1.0, GLINT));
            if first_highest == Some(i) {
                let at = pos2(x, body.top() - 3.0);
                painter.text(at, Align2::CENTER_BOTTOM, &bar.label, small.clone(), TEXT);
            }
        }
        let color = if hot { TEXT } else { MUTED };
        painter.text(area.center_bottom(), Align2::CENTER_BOTTOM, bar.name, small.clone(), color);
        response.on_hover_text(&bar.details);
    }
    ui.painter().hline(plot.x_range(), plot.bottom(), Stroke::new(1.0, GOLD_DIM));
}

pub struct Point {
    /// From 0 at the left to 1 at the right.
    pub at: f32,
    pub value: f64,
    /// Shown while the mouse is near.
    pub details: String,
}

/// Round values for the lines behind a chart, from at or below `low` to at or above `high`.
fn ticks(low: f64, high: f64) -> Vec<f64> {
    // Without a difference, some room around the line.
    let span = (high - low).max(high.abs() * 0.1).max(0.1);
    let rough = span / 3.0;
    let power = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0].map(|n| n * power).into_iter().find(|s| *s >= rough);
    let step = step.unwrap_or(10.0 * power);
    let (first, last) = ((low / step).floor() as i64, (high / step).ceil() as i64);
    (first..=last.max(first + 1)).map(|i| i as f64 * step).collect()
}

/// A line chart, with what to write below its left and right end. Needs a point.
pub fn line(ui: &mut Ui, points: &[Point], ends: [&str; 2]) {
    let size = vec2(ui.available_width(), 150.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let values = || points.iter().map(|point| point.value);
    let ticks = ticks(values().fold(f64::MAX, f64::min), values().fold(f64::MIN, f64::max));
    let (low, high) = (ticks[0], ticks[ticks.len() - 1]);
    let small = FontId::proportional(14.0);
    let painter = ui.painter();
    let decimals = if ticks[1] - low < 1.0 { 2 } else { 0 };
    let labels: Vec<_> = ticks
        .iter()
        .map(|tick| painter.layout_no_wrap(format!("{tick:.decimals$}"), small.clone(), MUTED))
        .collect();
    let widest = labels.iter().map(|label| label.size().x).fold(0.0, f32::max);
    let plot = Rect::from_min_max(rect.min + vec2(widest + 10.0, 10.0), rect.max - vec2(8.0, 24.0));
    let height = |value: f64| plot.bottom() - plot.height() * ((value - low) / (high - low)) as f32;
    for (tick, label) in ticks.iter().zip(labels) {
        let y = height(*tick);
        painter.hline(plot.x_range(), y, Stroke::new(1.0, GOLD_DARK));
        let at = pos2(plot.left() - 8.0 - label.size().x, y - label.size().y / 2.0);
        painter.galley(at, label, MUTED);
    }
    let [left, right] = ends;
    let below = rect.bottom();
    painter.text(pos2(plot.left(), below), Align2::LEFT_BOTTOM, left, small.clone(), MUTED);
    painter.text(pos2(plot.right(), below), Align2::RIGHT_BOTTOM, right, small, MUTED);

    let spots: Vec<_> = points
        .iter()
        .map(|point| pos2(plot.left() + plot.width() * point.at, height(point.value)))
        .collect();
    let wash = GOLD.gamma_multiply(0.22);
    for pair in spots.windows(2) {
        let mut mesh = Mesh::default();
        for spot in pair {
            mesh.colored_vertex(*spot, wash);
            mesh.colored_vertex(pos2(spot.x, plot.bottom()), Color32::TRANSPARENT);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        painter.add(mesh);
    }
    let shadow = spots.iter().map(|spot| *spot + vec2(0.0, 2.0)).collect();
    painter.add(Shape::line(shadow, Stroke::new(3.0, Color32::from_black_alpha(150))));
    painter.add(Shape::line(spots.clone(), Stroke::new(2.0, GOLD_LIT)));
    let dot = |spot: Pos2| {
        painter.circle_filled(spot, 6.0, SUNKEN);
        painter.circle_filled(spot, 4.0, GOLD_LIT);
    };
    dot(spots[spots.len() - 1]);
    if let Some(mouse) = response.hover_pos() {
        let distance = |i: &usize| (spots[*i].x - mouse.x).abs();
        let nearest = (0..spots.len()).min_by(|a, b| distance(a).total_cmp(&distance(b)));
        if let Some(i) = nearest {
            painter.vline(spots[i].x, plot.y_range(), Stroke::new(1.0, GOLD_DIM));
            dot(spots[i]);
            response.on_hover_text_at_pointer(&points[i].details);
        }
    }
}

/// Where a small line goes within an area, with its values from low to high.
fn spark(values: &[f64], area: Rect) -> Vec<Pos2> {
    /// Changes below this many percentage points do not fill the height.
    const LEAST: f64 = 10.0;
    let low = values.iter().copied().fold(f64::MAX, f64::min);
    let high = values.iter().copied().fold(f64::MIN, f64::max);
    let span = (high - low).max(LEAST);
    let low = f64::midpoint(low, high) - span / 2.0;
    let step = area.width() / (values.len() - 1).max(1) as f32;
    let height = |value: f64| area.bottom() - area.height() * ((value - low) / span) as f32;
    let spots = values.iter().enumerate();
    spots.map(|(i, value)| pos2(area.left() + step * i as f32, height(*value))).collect()
}

/// A small line without scales, for a list, over a faint one at the height where it starts.
pub fn sparkline(ui: &Ui, area: Rect, values: &[f64], color: Color32) {
    let spots = spark(values, area);
    let Some(first) = spots.first() else { return };
    ui.painter().hline(area.x_range(), first.y, Stroke::new(1.0, GOLD_DIM));
    ui.painter().add(Shape::line(spots, Stroke::new(2.0, color)));
}

/// The page's one main action.
pub fn main_button(ui: &mut Ui, enabled: bool, label: &str) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), sense);
    name_button(&response, enabled, label);
    let hot = enabled && (response.hovered() || response.has_focus());
    let (ember, edge, color) = match (enabled, hot) {
        (false, _) => (Color32::from_rgb(38, 28, 40), GOLD_DIM, MUTED),
        (true, false) => (BLOOD, BRONZE, TEXT),
        (true, true) => (BLOOD_LIT, BRONZE_LIT, Color32::WHITE),
    };
    let pressed = enabled && response.is_pointer_button_down_on();
    slab(ui.painter(), rect, ember, edge, pressed);
    let at = rect.center() + vec2(0.0, if pressed { 1.0 } else { 0.0 });
    raised_text(ui.painter(), at, Align2::CENTER_CENTER, label, 21.0, color);
    response
}

/// The outline of a pointed arch that fills `rect`, from its bottom left to its bottom right.
fn arch(rect: Rect, rise: f32) -> Vec<Pos2> {
    const STEPS: u8 = 10;
    // Each side is an arc that stops short of level, which makes the point.
    const END: f32 = 1.05;
    let side = |step: u8| {
        let angle = END * f32::from(step) / f32::from(STEPS);
        let across = (1.0 - angle.cos()) / (1.0 - END.cos()) * rect.width() / 2.0;
        (across, rect.top() + rise * (1.0 - angle.sin() / END.sin()))
    };
    let left = (0..=STEPS).map(&side).map(|(x, y)| pos2(rect.left() + x, y));
    let right = (0..STEPS).rev().map(side).map(|(x, y)| pos2(rect.right() - x, y));
    std::iter::once(rect.left_bottom())
        .chain(left)
        .chain(right)
        .chain(std::iter::once(rect.right_bottom()))
        .collect()
}

/// What an arch in the top strip leads to.
#[derive(Clone, Copy, PartialEq)]
pub enum Door {
    /// This very window.
    Here,
    Open,
    Closed,
}

/// The strip at the top of a window: a row of arches, then the page below, which this also paints.
/// Returns the arch that was clicked, and the strip itself for dragging the window.
pub fn doors(ui: &mut Ui, doors: &[(&str, Door)]) -> (Option<usize>, Response) {
    const SIZE: egui::Vec2 = vec2(74.0, 46.0);
    // A window without doors to others only needs a place to hold it.
    let (doors, height) = if doors.len() > 1 { (doors, SIZE.y) } else { (&[][..], 26.0) };
    let (row, strip) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::drag());
    let panel = ui.clip_rect().shrink(FRAME);
    cloth(ui, panel, 0.05);
    page(ui, Rect::from_min_max(pos2(panel.left(), row.bottom()), panel.max));
    let below = Rect::from_x_y_ranges(panel.x_range(), row.bottom()..=row.bottom() + 9.0);
    shade(ui.painter(), below, Color32::from_black_alpha(150), Color32::TRANSPARENT);
    page_edge(ui, pos2(panel.left(), row.bottom()), pos2(panel.right(), row.bottom()));
    let mut clicked = None;
    for (i, (label, door)) in doors.iter().enumerate() {
        let cell = Rect::from_min_size(row.min + vec2(SIZE.x * i as f32, 0.0), SIZE);
        let response = ui.interact(cell, ui.scope_id().with(label), Sense::click());
        let here = *door == Door::Here;
        if response.clicked() && !here {
            clicked = Some(i);
        }
        let top = cell.top() + if here { 0.0 } else { 9.0 };
        // This window's arch covers the line at the top of the page.
        let bottom = cell.bottom() + if here { 1.2 } else { -0.8 };
        let outline = arch(Rect::from_x_y_ranges(cell.x_range().shrink(2.0), top..=bottom), 20.0);
        let (light, dark, edge, color) = match door {
            Door::Here => (Color32::from_rgb(92, 60, 88), PAGE, GOLD_LIT, GOLD_LIT),
            _ if response.hovered() => (LIT, RAISED, GOLD, TEXT),
            Door::Open => (LIT, RAISED, GOLD, TEXT),
            Door::Closed => (RAISED, SUNKEN, GOLD_DIM, MUTED),
        };
        fill(ui.painter(), &outline, light, dark);
        ui.painter().add(worn(ui.painter(), row.min, &outline, 0.35));
        wire(ui.painter(), &outline, if here { 2.2 } else { 1.6 }, edge, false);
        let at = pos2(cell.center().x, cell.bottom() - 14.0);
        raised_text(ui.painter(), at, Align2::CENTER_CENTER, label, 16.5, color);
        if !here {
            let action = if *door == Door::Open { "Close" } else { "Open" };
            response.on_hover_text(format!("{action} the {label} window"));
        }
    }
    (clicked, strip)
}

/// Lit cloth, darker towards the bottom and the sides.
pub fn page(ui: &Ui, area: Rect) {
    let painter = ui.painter();
    shade(painter, area, PAGE, BACKGROUND.lerp_to_gamma(PAGE, 0.3));
    cloth(ui, area, 0.075);
    // A pool of light at the top, as if from a chandelier above the window.
    let lamp = Color32::from_rgba_unmultiplied(226, 160, 120, 30);
    let (left, right) = area.with_max_y(area.top() + 260.0).split_left_right_at_x(area.center().x);
    let clear = Color32::TRANSPARENT;
    blend(painter, left, [clear, lamp, clear, clear]);
    blend(painter, right, [lamp, clear, clear, clear]);
    let reach = area.width() * 0.16;
    inner_shadow(painter, area, 0.0, reach, 90);
}

/// The unlit cloth around the page.
pub fn surround(ui: &Ui, area: Rect) {
    ui.painter().rect_filled(area, 0.0, BACKGROUND);
    cloth(ui, area, 0.05);
}

pub fn page_edge(ui: &Ui, from: Pos2, to: Pos2) {
    wire(ui.painter(), &[from, to], 2.0, GOLD, false);
}

/// An entry of the dashboard's menu. The open one is an arch on its side that leads into the page,
/// which starts at the right edge of `ui`. Returns true when clicked.
pub fn menu_item(ui: &mut Ui, open: bool, label: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
    if open {
        let upright = Rect::from_min_size(Pos2::ZERO, vec2(rect.height(), rect.width() + 1.0));
        let outline: Vec<_> = arch(upright, 24.0)
            .into_iter()
            .map(|point| pos2(rect.left() + point.y, rect.top() + point.x))
            .collect();
        fill(ui.painter(), &outline, Color32::from_rgb(92, 60, 88), PAGE);
        ui.painter().add(worn(ui.painter(), rect.min, &outline, 0.35));
        wire(ui.painter(), &outline, 2.2, GOLD_LIT, false);
    }
    let color = match (open, response.hovered()) {
        (true, _) => GOLD_LIT,
        (false, true) => TEXT,
        (false, false) => MUTED,
    };
    let at = pos2(rect.left() + 30.0, rect.center().y);
    raised_text(ui.painter(), at, Align2::LEFT_CENTER, label, 22.0, color);
    response.clicked()
}

/// A price on an item in the game. `rich` ones stand out.
pub fn price_label(ui: &Ui, area: Rect, text: &str, size: f32, rich: bool) {
    let painter = ui.painter();
    let (edge, ink) = if rich { (GOLD_LIT, GOLD_LIT) } else { (BRONZE, TEXT) };
    painter.rect_filled(area, 0.0, BACKGROUND);
    painter.rect_stroke(area, 0.0, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    let font = egui::FontId::new(size, egui::FontFamily::Name("bold".into()));
    painter.text(area.center(), egui::Align2::CENTER_CENTER, text, font, ink);
}

/// One line of a list: columns start at the given fractions of the width. Returns its area.
pub fn row(ui: &mut Ui, columns: &[(f32, RichText)]) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return rect;
    }
    // A slab with rounded edges.
    let painter = ui.painter();
    shade(painter, rect, ROW, ROW_DARK);
    // From the list's own corner: rows differ, and keep their marks while scrolling.
    painter.add(worn(painter, ui.min_rect().min, &corners(rect), 0.3));
    painter.hline(
        rect.x_range(),
        rect.top() + 0.5,
        Stroke::new(1.0, Color32::from_rgb(104, 76, 100)),
    );
    painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.5, Color32::BLACK));
    row_text(ui, rect, columns);
    rect
}

pub fn row_header(ui: &mut Ui, columns: &[(f32, &str)]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let columns: Vec<_> =
        columns.iter().map(|(at, text)| (*at, RichText::new(*text).color(MUTED))).collect();
    row_text(ui, rect, &columns);
}

fn row_text(ui: &mut Ui, rect: Rect, columns: &[(f32, RichText)]) {
    for (i, (at, text)) in columns.iter().enumerate() {
        let end = columns.get(i + 1).map_or(1.0, |(next, _)| *next);
        let cell = Rect::from_x_y_ranges(
            rect.left() + 8.0 + rect.width() * at..=rect.left() + rect.width() * end,
            rect.y_range(),
        );
        let label = egui::Label::new(text.clone()).truncate();
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        // Not a scope, which would move what follows: rows out of sight skip this and must be as high.
        ui.new_child(egui::UiBuilder::new().max_rect(cell).layout(layout)).add(label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_lines_do_not_overstate_small_changes() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(70.0, 20.0));
        let height = |values: &[f64]| {
            let spots = spark(values, area);
            assert!(spots.iter().all(|spot| area.contains(*spot)), "{spots:?}");
            assert_eq!((spots[0].x, spots[spots.len() - 1].x), (0.0, 70.0));
            spots[0].y - spots[spots.len() - 1].y
        };
        assert_eq!(height(&[0.0, 50.0, 300.0]), 20.0);
        assert_eq!(height(&[0.0, -50.0]), -20.0);
        assert!((height(&[0.0, 1.0]) - 2.0).abs() < 1e-3);
    }

    #[test]
    fn the_weave_repeats_without_a_seam() {
        for (x, y) in [(0.0, 3.0), (17.0, 0.0), (30.5, 77.0), (51.0, 140.0)] {
            let here = thread(x, y);
            for (right, down) in [(1.0, 0.0), (0.0, 1.0), (0.5, 0.5)] {
                let there = thread(x + right * REPEAT.x, y + down * REPEAT.y);
                assert!((here - there).abs() < 0.01, "{x} {y}: {here} {there}");
            }
        }
    }

    #[test]
    fn rounds_the_values_beside_a_chart() {
        assert_eq!(ticks(12.0, 357.0), [0.0, 200.0, 400.0]);
        assert_eq!(ticks(310.0, 357.0), [300.0, 320.0, 340.0, 360.0]);
        for (low, high) in [(0.0, 0.0), (100.0, 100.0), (0.003, 0.004), (99_999.0, 100_001.0)] {
            let ticks = ticks(low, high);
            assert!((2..=6).contains(&ticks.len()), "{ticks:?}");
            assert!(ticks[0] <= low && ticks[ticks.len() - 1] >= high, "{ticks:?}");
        }
    }
}
