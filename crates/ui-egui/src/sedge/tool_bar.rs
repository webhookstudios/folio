//! Inline Sedge mode switcher + contextual icon-only PDF tools for the top header bar.

use egui::{Align2, CornerRadius, Rect, Role, Sense, Stroke, WidgetInfo, vec2};
use folio_engine::commands;

use crate::theme::{self, Tokens};
use crate::{Mode, PdfCraftApp, QuickTool, comments, fill_sign, icons, widgets};

const SEG_HEIGHT: f32 = 28.0;
const TOOL_BTN_SIZE: f32 = 30.0;

const MODES: [(Mode, &str); 4] = [(Mode::AllTools, "All tools"), (Mode::Edit, "Edit"), (Mode::Convert, "Convert"), (Mode::Sign, "E-Sign")];

struct ToolItem {
    id: &'static str,
    icon: &'static str,
    fallback_label: &'static str,
    active: fn(&PdfCraftApp) -> bool,
}

const fn item(id: &'static str, icon: &'static str, fallback_label: &'static str, active: fn(&PdfCraftApp) -> bool) -> ToolItem {
    ToolItem { id, icon, fallback_label, active }
}

const ALL_TOOLS: &[ToolItem] = &[
    item("view.select_tool", "mouse-pointer-2", "Select", |a| a.quick_tool == QuickTool::Select),
    item("comment.highlight", "highlighter", "Highlight text", |a| a.quick_tool == QuickTool::Comment(comments::CommentTool::Highlight)),
    item("comment.note", "message-square", "Add a sticky note", |a| a.quick_tool == QuickTool::Comment(comments::CommentTool::Note)),
    item("edit.edit_text", "pencil", "Edit text & images", |a| a.quick_tool == QuickTool::EditText),
    item("ocr.recognize", "scan-text", "Recognize text…", |_| false),
    item("page.organize", "layout-grid", "Organize pages", |a| a.active.and_then(|i| a.views.get(i)).is_some_and(|v| v.organize)),
    item("redact.mark", "eye-off", "Redact text and images", |a| a.quick_tool == QuickTool::Redact),
    item("sign.fill.signature", "signature", "Fill & Sign: sign", |a| a.quick_tool == QuickTool::Fill(fill_sign::FillTool::Signature)),
];

const EDIT_TOOLS: &[ToolItem] = &[
    item("view.select_tool", "mouse-pointer-2", "Select", |a| a.quick_tool == QuickTool::Select),
    item("edit.edit_text", "pencil", "Edit text & images", |a| a.quick_tool == QuickTool::EditText),
    item("edit.text", "type", "Add text", |a| a.quick_tool == QuickTool::AddText),
    item("edit.image", "image-plus", "Add image…", |_| false),
    item("comment.highlight", "highlighter", "Highlight text", |a| a.quick_tool == QuickTool::Comment(comments::CommentTool::Highlight)),
    item("comment.note", "sticky-note", "Add a sticky note", |a| a.quick_tool == QuickTool::Comment(comments::CommentTool::Note)),
    item("edit.link", "link-2", "Add or edit links", |a| a.quick_tool == QuickTool::Link),
    item("redact.mark", "eye-off", "Redact text and images", |a| a.quick_tool == QuickTool::Redact),
    item("page.rotate", "rotate-cw", "Rotate pages clockwise", |_| false),
];

const CONVERT_TOOLS: &[ToolItem] = &[
    item("ocr.recognize", "scan-text", "Recognize text…", |_| false),
    item("export.docx", "file-text", "Export to Word…", |_| false),
    item("export.image", "image", "Export to image…", |_| false),
    item("page.combine", "files", "Combine files…", |a| a.combine_showing()),
    item("page.split", "scissors", "Split document…", |_| false),
    item("optimize.reduce", "minimize-2", "Reduce file size…", |_| false),
];

const SIGN_TOOLS: &[ToolItem] = &[
    item("sign.fill.text", "type", "Fill & Sign: add text", |a| a.quick_tool == QuickTool::Fill(fill_sign::FillTool::Text)),
    item("sign.fill.check", "check", "Fill & Sign: checkmark", |a| a.quick_tool == QuickTool::Fill(fill_sign::FillTool::Check)),
    item("sign.fill.signature", "signature", "Fill & Sign: sign", |a| a.quick_tool == QuickTool::Fill(fill_sign::FillTool::Signature)),
    item("sign.fill.initials", "pen-tool", "Fill & Sign: initials", |a| a.quick_tool == QuickTool::Fill(fill_sign::FillTool::Initials)),
    item("sign.digital", "shield-check", "Digitally sign", |a| matches!(a.quick_tool, QuickTool::SignArea { .. })),
    item("sign.validate", "badge-check", "Validate all signatures", |_| false),
];

fn tools_for(mode: Mode) -> &'static [ToolItem] {
    match mode {
        Mode::AllTools => ALL_TOOLS,
        Mode::Edit => EDIT_TOOLS,
        Mode::Convert => CONVERT_TOOLS,
        Mode::Sign => SIGN_TOOLS,
        Mode::Read => &[],
    }
}

/// Renders the segmented mode switcher inline when width permits, or folds into a compact dropdown
/// menu on narrow windows (`MIN_WINDOW_SIZE`).
pub(crate) fn show_mode_switcher(app: &mut PdfCraftApp, ui: &mut egui::Ui, t: &Tokens, reserved_right: f32) {
    let seg_widths: Vec<f32> = MODES.iter().map(|(_, label)| widgets::text_width(ui, tl!(*label), &theme::semibold(12.5)) + 20.0).collect();
    let total_w: f32 = seg_widths.iter().sum::<f32>() + 4.0 + 2.0 * (MODES.len().saturating_sub(1) as f32);
    if ui.available_width() >= total_w + reserved_right + 16.0 {
        let (outer, _) = ui.allocate_exact_size(vec2(total_w, SEG_HEIGHT + 2.0), Sense::hover());
        ui.painter().rect(outer, CornerRadius::same(8), t.field, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        let mut x = outer.left() + 2.0;
        let top = outer.top() + 2.0;
        for ((mode, label), seg_w) in MODES.iter().zip(seg_widths) {
            let rect = Rect::from_min_size(egui::pos2(x, top), vec2(seg_w, SEG_HEIGHT - 2.0));
            let active = app.mode == *mode;
            if draw_segment(ui, t, rect, tl!(*label), active, *mode).clicked() {
                app.switch_mode(*mode, true);
            }
            x += seg_w + 2.0;
        }
        return;
    }
    let current = if app.mode == Mode::Read { tl!("Read") } else { tl!(MODES.iter().find(|(m, _)| *m == app.mode).map_or("All tools", |(_, l)| *l)) };
    let resp = widgets::ghost_button_sized(ui, "chevron-down", current, SEG_HEIGHT);
    egui::Popup::menu(&resp).id(resp.id.with("sedge_mode_menu")).show(|ui| {
        ui.set_min_width(160.0);
        for (mode, label) in MODES {
            if ui.add(egui::Button::selectable(app.mode == mode, tl!(label))).clicked() {
                app.switch_mode(mode, true);
                ui.close();
            }
        }
    });
}

fn draw_segment(ui: &mut egui::Ui, t: &Tokens, rect: Rect, label: &str, active: bool, mode: Mode) -> egui::Response {
    let resp = ui.interact(rect, ui.scope_id().with(("sedge_mode_seg", mode as u8)), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, active, label));
    let press = theme::Press::track(ui, &resp);
    if active {
        ui.painter().rect(rect, CornerRadius::same(6), t.card, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    } else {
        press.wash(ui, rect, 6, false);
    }
    let font = if active { theme::semibold(12.5) } else { theme::medium(12.5) };
    let color = if active { t.text } else { t.text_muted };
    ui.painter().text(rect.center() + press.offset(), Align2::CENTER_CENTER, label, font, color);
    theme::hand(resp)
}

/// Renders contextual icon-only PDF quick-tool buttons for the active mode while horizontal room allows.
pub(crate) fn show_contextual_tools(app: &mut PdfCraftApp, ui: &mut egui::Ui, t: &Tokens, reserved_right: f32) {
    let items = tools_for(app.mode);
    if items.is_empty() || ui.available_width() < reserved_right + 48.0 {
        return;
    }
    ui.add_space(4.0);
    ui.painter().vline(ui.cursor().left(), ui.max_rect().y_range().shrink(12.0), Stroke::new(1.0, t.divider));
    ui.add_space(6.0);
    for tool in items {
        if ui.available_width() < reserved_right + TOOL_BTN_SIZE + 6.0 {
            break;
        }
        let spec = commands::command(tool.id);
        let enabled = spec.is_some_and(|c| app.command_enabled(c));
        let active = (tool.active)(app);
        let label = spec.map_or_else(|| tl!(tool.fallback_label), |s| tl!(s.label));
        let a11y_label = format!("Toolbar: {label}");
        let clicked =
            ui.add_enabled_ui(enabled, |ui| icons::labeled_button(ui, tool.icon, TOOL_BTN_SIZE, active, &a11y_label, label)).inner.clicked();
        if clicked {
            app.run_command(tool.id);
        }
    }
}
