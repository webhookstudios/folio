//! Miniature preview of Folio in a Sedge palette, shown beside a hovered theme row.

use egui::{Color32, Pos2, Rect, Stroke, vec2};

use crate::theme::{self, ThemeKind, Tokens};

/// Shows a miniature preview of Folio in palette `id` beside `row`.
pub(crate) fn show(ctx: &egui::Context, id: &str, label: &str, dark: bool, row: Rect) {
    let kind = if dark { ThemeKind::Dark } else { ThemeKind::Light };
    let t = Tokens::for_palette(kind, id);
    let size = vec2(248.0, 168.0);
    let screen = ctx.content_rect();
    let x = if row.right() + 16.0 + size.x <= screen.right() { row.right() + 16.0 } else { row.left() - 16.0 - size.x };
    let at = Pos2::new(x.max(screen.left() + 4.0), (row.top() - 40.0).clamp(screen.top() + 4.0, screen.bottom() - size.y - 4.0));
    egui::Area::new(egui::Id::unique("sedge.themePreview")).order(egui::Order::Tooltip).fixed_pos(at).interactable(false).show(ctx, |ui| {
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let p = ui.painter();
        let frame = Rect::from_min_size(rect.min, size);
        p.rect_filled(frame.expand(1.0), 9.0, t.border);
        p.rect_filled(frame, 8.0, t.chrome);
        // Tab strip and primary accent pill.
        let bar = Rect::from_min_size(frame.min, vec2(size.x, 18.0));
        p.rect_filled(bar, egui::CornerRadius { nw: 8, ne: 8, ..Default::default() }, t.titlebar);
        p.rect_filled(Rect::from_min_size(bar.min + vec2(8.0, 4.0), vec2(52.0, 12.0)), 4.0, t.panel);
        p.text(bar.center(), egui::Align2::CENTER_CENTER, label, theme::medium(9.5), t.text);
        let button = Rect::from_min_size(Pos2::new(frame.right() - 36.0, frame.top() + 4.0), vec2(28.0, 10.0));
        p.rect_filled(button, 4.0, t.accent);
        // Mode bar.
        let tools = Rect::from_min_size(Pos2::new(frame.left(), bar.bottom()), vec2(size.x, 14.0));
        p.rect_filled(tools, 0.0, t.chrome);
        for i in 0..8 {
            let x = tools.left() + 10.0 + i as f32 * 14.0;
            let c = if i == 0 { t.accent } else { t.text_muted };
            p.rect_filled(Rect::from_center_size(Pos2::new(x, tools.center().y), vec2(8.0, 6.0)), 1.5, c);
        }
        p.hline(frame.x_range(), tools.bottom(), Stroke::new(1.0, t.divider));
        // Left tool panel, PDF pasteboard + white page, right rail.
        let body = Rect::from_min_max(Pos2::new(frame.left(), tools.bottom() + 1.0), frame.max);
        let left = Rect::from_min_size(body.min, vec2(56.0, body.height()));
        p.rect_filled(left, egui::CornerRadius { sw: 8, ..Default::default() }, t.panel);
        p.rect_filled(Rect::from_min_size(left.min + vec2(4.0, 8.0), vec2(3.0, 12.0)), 1.0, t.accent);
        for i in 0..4 {
            p.rect_filled(Rect::from_min_size(left.min + vec2(12.0, 8.0 + i as f32 * 22.0), vec2(36.0, 16.0)), 4.0, t.card);
        }
        let right = Rect::from_min_max(Pos2::new(body.right() - 24.0, body.top()), body.max);
        p.rect_filled(right, egui::CornerRadius { se: 8, ..Default::default() }, t.panel);
        for i in 0..4 {
            p.rect_filled(Rect::from_min_size(right.min + vec2(7.0, 10.0 + i as f32 * 18.0), vec2(10.0, 10.0)), 3.0, t.text_muted);
        }
        let canvas = Rect::from_min_max(Pos2::new(left.right(), body.top()), Pos2::new(right.left(), body.bottom()));
        p.rect_filled(canvas, 0.0, t.pasteboard);
        let page = Rect::from_min_max(canvas.min + vec2(18.0, 8.0), Pos2::new(canvas.right() - 18.0, canvas.bottom()));
        p.rect_filled(page, 2.0, Color32::WHITE);
        p.rect_filled(Rect::from_min_size(page.min + vec2(10.0, 10.0), vec2(72.0, 7.0)), 1.5, Color32::from_gray(40));
        for i in 0..6 {
            let w = if i % 3 == 2 { 60.0 } else { page.width() - 20.0 };
            p.rect_filled(Rect::from_min_size(page.min + vec2(10.0, 24.0 + i as f32 * 9.0), vec2(w, 4.0)), 1.0, Color32::from_gray(170));
        }
    });
}
