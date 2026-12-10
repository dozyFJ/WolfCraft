//! Strike Arena controls on the HUD: one weapon button that opens a radial weapon wheel (as in
//! CS2), a shop button with the buy menu, and the money. Everything is drawn here and its
//! geometry is published in `GEOM` (points) for the touch layer, which does the tapping.

use crate::gui_renderer::GuiIcons;
use crate::theme_manager::{Palette, bold_font};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Rounding, Shape, Stroke, Vec2};
use std::f32::consts::{PI, TAU};
use wolfcraft_engine::items::ItemStack;

/// One buy-menu card.
#[derive(Clone, Debug)]
pub struct ShopCard {
    pub stack: ItemStack,
    pub name: String,
    pub price: i32,
    /// Affordable and there is room for it.
    pub enabled: bool,
    /// Small second line ("есть", "нет места", …).
    pub note: String,
}

/// What the game tells the HUD about the shooter controls.
#[derive(Clone, Debug, Default)]
pub struct ShooterUi {
    pub wheel_open: bool,
    pub shop_open: bool,
    pub money: i32,
    /// Rounds left for the weapon in hand (None for grenades and the like).
    pub ammo: Option<u32>,
    pub cards: Vec<ShopCard>,
}

/// Where things are on screen, in points.
#[derive(Clone, Debug, Default)]
pub struct Geom {
    pub weapon_btn: [f32; 4],
    pub shop_btn: [f32; 4],
    /// Wheel: centre x, centre y, outer radius, inner radius.
    pub wheel: [f32; 4],
    /// Hotbar slots shown on the wheel, in order, starting at the top and going clockwise.
    pub wheel_slots: Vec<usize>,
    pub cards: Vec<[f32; 4]>,
    pub panel: [f32; 4],
    pub close: [f32; 4],
}

pub static GEOM: std::sync::RwLock<Geom> = std::sync::RwLock::new(Geom {
    weapon_btn: [0.0; 4],
    shop_btn: [0.0; 4],
    wheel: [0.0; 4],
    wheel_slots: Vec::new(),
    cards: Vec::new(),
    panel: [0.0; 4],
    close: [0.0; 4],
});

/// Which wheel segment a point falls on (None outside the ring).
pub fn wheel_pick(wheel: [f32; 4], n: usize, p: (f32, f32)) -> Option<usize> {
    if n == 0 || wheel[2] <= 0.0 {
        return None;
    }
    let (dx, dy) = (p.0 - wheel[0], p.1 - wheel[1]);
    let d = dx.hypot(dy);
    if d < wheel[3] * 0.55 || d > wheel[2] * 1.25 {
        return None;
    }
    // Angle clockwise from the top, shifted so that segment 0 is centred on the top.
    let mut a = dx.atan2(-dy);
    a += PI / n as f32;
    let a = a.rem_euclid(TAU);
    Some(((a / (TAU / n as f32)) as usize).min(n - 1))
}

fn contains(r: [f32; 4], p: (f32, f32)) -> bool {
    r[2] > r[0] && p.0 >= r[0] && p.0 <= r[2] && p.1 >= r[1] && p.1 <= r[3]
}

pub fn rect_contains(r: [f32; 4], p: (f32, f32)) -> bool {
    contains(r, p)
}

fn arr(r: Rect) -> [f32; 4] {
    [r.min.x, r.min.y, r.max.x, r.max.y]
}

fn ring_segment(painter: &Painter, c: Pos2, r0: f32, r1: f32, a0: f32, a1: f32, color: Color32) {
    let steps = (((a1 - a0) / 0.07).ceil() as usize).max(2);
    let mut m = egui::Mesh::default();
    for i in 0..=steps {
        let a = a0 + (a1 - a0) * i as f32 / steps as f32;
        let d = Vec2::new(a.sin(), -a.cos());
        m.colored_vertex(c + d * r0, color);
        m.colored_vertex(c + d * r1, color);
    }
    for i in 0..steps as u32 {
        let k = i * 2;
        m.add_triangle(k, k + 1, k + 2);
        m.add_triangle(k + 1, k + 3, k + 2);
    }
    painter.add(Shape::mesh(m));
}

/// Draws the weapon and shop buttons (and the wheel / shop when open) and publishes `GEOM`.
#[allow(clippy::too_many_arguments)]
pub fn draw(painter: &Painter, icons: &GuiIcons, p: &Palette, screen: Rect, anchor: Pos2, slots: &[Option<ItemStack>], selected: usize, ui: &ShooterUi) {
    let mut g = Geom::default();
    let dark = Color32::from_rgba_unmultiplied(14, 16, 22, 215);
    let rim = Color32::from_white_alpha(90);
    // --- Weapon button (centre) and shop button (right of it), money to the left.
    let wr = 31.0;
    let wc = anchor;
    painter.circle_filled(wc, wr, dark);
    painter.circle_stroke(wc, wr, Stroke::new(2.0, p.accent));
    if let Some(Some(st)) = slots.get(selected) {
        icons.paint_stack(painter, Rect::from_center_size(wc - Vec2::new(0.0, 3.0), Vec2::splat(wr * 1.35)), st);
    }
    if let Some(n) = ui.ammo {
        painter.text(wc + Vec2::new(0.0, wr - 7.0), Align2::CENTER_CENTER, n.to_string(), bold_font(12.0), if n == 0 { Color32::from_rgb(255, 110, 100) } else { Color32::WHITE });
    }
    g.weapon_btn = arr(Rect::from_center_size(wc, Vec2::splat(wr * 2.0)));
    let sc = wc + Vec2::new(wr + 34.0, 4.0);
    let sr = 24.0;
    painter.circle_filled(sc, sr, dark);
    painter.circle_stroke(sc, sr, Stroke::new(1.8, if ui.shop_open { p.accent } else { rim }));
    painter.text(sc, Align2::CENTER_CENTER, "$", bold_font(26.0), Color32::from_rgb(120, 230, 130));
    painter.text(sc + Vec2::new(0.0, sr + 8.0), Align2::CENTER_CENTER, "Магазин", FontId::proportional(10.5), Color32::from_white_alpha(190));
    g.shop_btn = arr(Rect::from_center_size(sc, Vec2::splat(sr * 2.0)));
    let money = format!("${}", ui.money);
    let mw = painter.layout_no_wrap(money.clone(), bold_font(16.0), Color32::WHITE).size().x + 20.0;
    let mr = Rect::from_center_size(wc - Vec2::new(wr + 14.0 + mw * 0.5, -2.0), Vec2::new(mw, 26.0));
    painter.rect_filled(mr, Rounding::same(13.0), Color32::from_black_alpha(170));
    painter.rect_stroke(mr, Rounding::same(13.0), Stroke::new(1.2, Color32::from_rgb(90, 190, 100)));
    painter.text(mr.center(), Align2::CENTER_CENTER, money, bold_font(16.0), Color32::from_rgb(140, 240, 150));

    // --- Weapon wheel.
    if ui.wheel_open {
        painter.rect_filled(screen, 0.0, Color32::from_black_alpha(110));
        let order: Vec<usize> = slots.iter().take(9).enumerate().filter(|(_, s)| s.is_some()).map(|(i, _)| i).collect();
        let n = order.len().max(1);
        let c = screen.center();
        let r_out = (screen.height() * 0.44).min(210.0);
        let r_in = r_out * 0.42;
        let gap = 0.035;
        for (k, slot) in order.iter().enumerate() {
            let mid = TAU * k as f32 / n as f32;
            let (a0, a1) = (mid - PI / n as f32 + gap, mid + PI / n as f32 - gap);
            let sel = *slot == selected;
            let col = if sel { Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 215) } else { Color32::from_rgba_unmultiplied(18, 22, 30, 215) };
            ring_segment(painter, c, r_in, r_out, a0, a1, col);
            let d = Vec2::new(mid.sin(), -mid.cos());
            let at = c + d * (r_in + r_out) * 0.5;
            if let Some(Some(st)) = slots.get(*slot) {
                icons.paint_stack(painter, Rect::from_center_size(at, Vec2::splat((r_out - r_in) * 0.62)), st);
                painter.text(at + Vec2::new(0.0, (r_out - r_in) * 0.36), Align2::CENTER_CENTER, st.info().name, FontId::proportional(11.0), Color32::from_white_alpha(220));
            }
            painter.text(at + d * -((r_out - r_in) * 0.4), Align2::CENTER_CENTER, (slot + 1).to_string(), FontId::proportional(10.0), Color32::from_white_alpha(120));
        }
        painter.circle_filled(c, r_in - 8.0, Color32::from_rgba_unmultiplied(10, 12, 18, 225));
        let name = slots.get(selected).and_then(|s| s.as_ref()).map(|s| s.info().name).unwrap_or("");
        painter.text(c, Align2::CENTER_CENTER, name, bold_font(15.0), Color32::WHITE);
        g.wheel = [c.x, c.y, r_out, r_in];
        g.wheel_slots = order;
    }

    // --- Buy menu.
    if ui.shop_open {
        painter.rect_filled(screen, 0.0, Color32::from_black_alpha(130));
        let w = (screen.width() - 40.0).min(660.0);
        let h = (screen.height() - 24.0).min(370.0);
        let panel = Rect::from_center_size(screen.center(), Vec2::new(w, h));
        painter.rect_filled(panel, Rounding::same(16.0), Color32::from_rgba_unmultiplied(12, 15, 22, 242));
        painter.rect_stroke(panel, Rounding::same(16.0), Stroke::new(1.5, Color32::from_white_alpha(70)));
        painter.text(panel.left_top() + Vec2::new(18.0, 20.0), Align2::LEFT_CENTER, "Магазин", bold_font(20.0), Color32::WHITE);
        painter.text(panel.center_top() + Vec2::new(0.0, 20.0), Align2::CENTER_CENTER, format!("${}", ui.money), bold_font(20.0), Color32::from_rgb(140, 240, 150));
        let close = Rect::from_center_size(panel.right_top() + Vec2::new(-26.0, 24.0), Vec2::splat(34.0));
        painter.rect_filled(close, Rounding::same(10.0), Color32::from_white_alpha(28));
        painter.line_segment([close.center() + Vec2::new(-6.0, -6.0), close.center() + Vec2::new(6.0, 6.0)], Stroke::new(2.4, Color32::WHITE));
        painter.line_segment([close.center() + Vec2::new(-6.0, 6.0), close.center() + Vec2::new(6.0, -6.0)], Stroke::new(2.4, Color32::WHITE));
        g.close = arr(close);
        g.panel = arr(panel);
        let cols = if w > 480.0 { 4 } else { 3 };
        let rows = ui.cards.len().div_ceil(cols).max(1);
        let area = Rect::from_min_max(panel.min + Vec2::new(14.0, 52.0), panel.max - Vec2::new(14.0, 14.0));
        let sp = 8.0;
        let cw = (area.width() - sp * (cols as f32 - 1.0)) / cols as f32;
        let ch = ((area.height() - sp * (rows as f32 - 1.0)) / rows as f32).min(96.0);
        for (i, card) in ui.cards.iter().enumerate() {
            let (cx, cy) = (i % cols, i / cols);
            let r = Rect::from_min_size(area.min + Vec2::new(cx as f32 * (cw + sp), cy as f32 * (ch + sp)), Vec2::new(cw, ch));
            let a = if card.enabled { 1.0 } else { 0.45 };
            painter.rect_filled(r, Rounding::same(10.0), Color32::from_rgba_unmultiplied(30, 36, 48, (230.0 * a) as u8));
            painter.rect_stroke(r, Rounding::same(10.0), Stroke::new(1.2, if card.enabled { Color32::from_rgb(90, 190, 100) } else { Color32::from_white_alpha(40) }));
            let ic = Rect::from_min_size(r.min + Vec2::new(6.0, 6.0), Vec2::splat((ch - 12.0).min(46.0)));
            icons.paint_stack(painter, ic, &card.stack);
            let tx = ic.right() + 6.0;
            painter.text(Pos2::new(tx, r.top() + ch * 0.28), Align2::LEFT_CENTER, &card.name, FontId::proportional(12.5), Color32::from_white_alpha((255.0 * a) as u8));
            painter.text(Pos2::new(tx, r.top() + ch * 0.58), Align2::LEFT_CENTER, format!("${}", card.price), bold_font(15.0), Color32::from_rgba_unmultiplied(140, 240, 150, (255.0 * a) as u8));
            if !card.note.is_empty() {
                painter.text(Pos2::new(tx, r.top() + ch * 0.84), Align2::LEFT_CENTER, &card.note, FontId::proportional(10.5), Color32::from_white_alpha(140));
            }
            g.cards.push(arr(r));
        }
    }
    if let Ok(mut w) = GEOM.write() {
        *w = g;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_segments_start_at_the_top_and_go_clockwise() {
        let w = [100.0, 100.0, 80.0, 30.0];
        // Four segments: top, right, bottom, left.
        assert_eq!(wheel_pick(w, 4, (100.0, 40.0)), Some(0));
        assert_eq!(wheel_pick(w, 4, (160.0, 100.0)), Some(1));
        assert_eq!(wheel_pick(w, 4, (100.0, 160.0)), Some(2));
        assert_eq!(wheel_pick(w, 4, (40.0, 100.0)), Some(3));
        // The hub and far outside pick nothing.
        assert_eq!(wheel_pick(w, 4, (100.0, 100.0)), None);
        assert_eq!(wheel_pick(w, 4, (400.0, 100.0)), None);
        // A single segment covers the whole ring.
        assert_eq!(wheel_pick(w, 1, (100.0, 160.0)), Some(0));
        assert_eq!(wheel_pick(w, 0, (100.0, 40.0)), None);
    }

    #[test]
    fn rects_contain_points() {
        assert!(rect_contains([0.0, 0.0, 10.0, 10.0], (5.0, 5.0)));
        assert!(!rect_contains([0.0, 0.0, 10.0, 10.0], (11.0, 5.0)));
        assert!(!rect_contains([0.0; 4], (0.0, 0.0)), "an unset rect is empty");
    }
}
