//! Unified 48 px Sedge top bar: Undo/Redo, Save-status badge, inline mode switcher, contextual tools,
//! command search, Save, Print, teal Export pill, and Main menu (`⋯`).

use egui::{Align, Align2, CornerRadius, Layout, Role, Sense, Stroke, WidgetInfo, vec2};
use folio_engine::commands;

use crate::theme::{self, Tokens};
use crate::{Dialog, PdfCraftApp, PropsTab, RightPanel, icons, widgets};

const HEADER_HEIGHT: f32 = 48.0;
const BTN_SIZE: f32 = 30.0;
const SEARCH_MIN_W: f32 = 150.0;
const SEARCH_MAX_W: f32 = 210.0;

const EXPORT_ITEMS: &[&str] = &["export.docx", "export.pptx", "export.image", "export.html", "export.rtf", "export.text"];

/// Renders the unified single-row Sedge header bar (`48 px` tall).
pub(crate) fn show(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let hidden = app.hidden_interface();
    let window_w = ui.ctx().content_rect().width();
    egui::Panel::top("sedge_header")
        .exact_size(HEADER_HEIGHT)
        .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(10, 0)).stroke(Stroke::new(1.0, t.divider)))
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let has_doc = app.active.is_some();
                let show_tools = !hidden.toolbar;
                if show_tools && has_doc {
                    show_history_and_status(app, ui, &t, window_w >= 560.0);
                }
                let export_w = export_pill_width(ui);
                let right_min = BTN_SIZE + if show_tools { export_w + 3.0 * BTN_SIZE + 24.0 } else { 0.0 };
                if show_tools {
                    super::tool_bar::show_mode_switcher(app, ui, &t, right_min);
                    let right_with_search = right_min - BTN_SIZE + 180.0;
                    super::tool_bar::show_contextual_tools(app, ui, &t, right_with_search);
                }
                let avail_for_search = (ui.available_width() - (right_min - BTN_SIZE) - 12.0).max(0.0);
                let inline_search_w = (show_tools && avail_for_search >= SEARCH_MIN_W).then(|| avail_for_search.clamp(SEARCH_MIN_W, SEARCH_MAX_W));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    show_main_menu_button(app, ui, hidden.menubar);
                    if show_tools {
                        show_export_button(app, ui, has_doc);
                        show_print_button(app, ui, has_doc);
                        show_save_button(app, ui, has_doc);
                        show_search_trigger(app, ui, inline_search_w);
                    }
                });
            });
        });
}

fn show_history_and_status(app: &mut PdfCraftApp, ui: &mut egui::Ui, t: &Tokens, show_status: bool) {
    let can_undo = commands::command("edit.undo").is_some_and(|c| app.command_enabled(c));
    let undo_tip = crate::commands::command_tip(ui.ctx(), tl!("Undo ({key})"), "edit.undo");
    if ui.add_enabled_ui(can_undo, |ui| icons::button(ui, "undo-2", BTN_SIZE, false, &undo_tip)).inner.clicked() {
        app.run_command("edit.undo");
    }
    let can_redo = commands::command("edit.redo").is_some_and(|c| app.command_enabled(c));
    let redo_tip = crate::commands::command_tip(ui.ctx(), tl!("Redo ({key})"), "edit.redo");
    if ui.add_enabled_ui(can_redo, |ui| icons::button(ui, "redo-2", BTN_SIZE, false, &redo_tip)).inner.clicked() {
        app.run_command("edit.redo");
    }
    if show_status {
        show_status_pill(app, ui, t);
    }
    ui.add_space(4.0);
    ui.painter().vline(ui.cursor().left(), ui.max_rect().y_range().shrink(12.0), Stroke::new(1.0, t.divider));
    ui.add_space(6.0);
}

fn show_status_pill(app: &mut PdfCraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let Some((_, id)) = app.active_ids() else { return };
    let Some(doc) = app.session.get(id) else { return };
    let status = if doc.dirty {
        tl!("Edited")
    } else if doc.path.is_some() {
        tl!("Saved")
    } else {
        tl!("Not saved")
    };
    let font = theme::medium(12.0);
    let w = (widgets::text_width(ui, status, &font) + 16.0).max(68.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, status));
    let press = theme::Press::track(ui, &resp);
    let fill = press.fill(t.field, t.hover, t.pressed);
    ui.painter().rect(rect, CornerRadius::same(13), fill, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let color = if doc.dirty { t.text } else { t.text_muted };
    ui.painter().text(rect.center() + press.offset(), Align2::CENTER_CENTER, status, font, color);
    let tip = crate::commands::command_tip(ui.ctx(), tl!("Document properties ({key})"), "file.properties");
    if theme::hand(resp).on_hover_text(tip).clicked() {
        app.dialog = Some(Dialog::Properties(PropsTab::Description));
    }
}

fn export_pill_width(ui: &mut egui::Ui) -> f32 {
    widgets::text_width(ui, tl!("Export"), &theme::medium(12.5)) + 26.0
}

fn show_search_trigger(app: &mut PdfCraftApp, ui: &mut egui::Ui, inline_width: Option<f32>) {
    let opened = match inline_width {
        Some(w) => widgets::search_box(ui, tl!("Find tools and commands"), w).clicked(),
        None => icons::button(ui, "search", BTN_SIZE, false, tl!("Find tools and commands")).clicked(),
    };
    if opened {
        app.palette_open = true;
    }
}

fn show_save_button(app: &mut PdfCraftApp, ui: &mut egui::Ui, has_doc: bool) {
    let tip = crate::commands::command_tip(ui.ctx(), tl!("Save ({key})"), "file.save");
    let clicked = ui.add_enabled_ui(has_doc, |ui| icons::button(ui, "save", BTN_SIZE, false, &tip)).inner.clicked();
    if clicked {
        app.run_command("file.save");
    }
}

fn show_print_button(app: &mut PdfCraftApp, ui: &mut egui::Ui, has_doc: bool) {
    let tip = crate::commands::command_tip(ui.ctx(), tl!("Print ({key})"), "print.dialog");
    let may_print = !has_doc || commands::command("print.dialog").is_some_and(|c| app.command_enabled(c));
    let mut print = ui.add_enabled_ui(has_doc && may_print, |ui| icons::button(ui, "printer", BTN_SIZE, false, &tip)).inner;
    if has_doc && !may_print {
        print = print.on_disabled_hover_text(crate::print_refused());
    }
    if print.clicked() {
        app.run_command("print.dialog");
    }
}

fn show_export_button(app: &mut PdfCraftApp, ui: &mut egui::Ui, has_doc: bool) {
    let resp = ui.add_enabled_ui(has_doc, |ui| widgets::pill_button(ui, tl!("Export"), true)).inner;
    resp.ctx.accesskit_node_builder(resp.id, |n| {
        n.set_label(tl!("Export…"));
    });
    if !has_doc {
        return;
    }
    egui::Popup::menu(&resp).id(resp.id.with("sedge_export_menu")).show(|ui| {
        ui.set_min_width(210.0);
        for &id in EXPORT_ITEMS {
            export_command_row(app, ui, id);
        }
        ui.separator();
        export_command_row(app, ui, "file.save_as");
        export_command_row(app, ui, "print.dialog");
    });
}

fn export_command_row(app: &mut PdfCraftApp, ui: &mut egui::Ui, id: &str) {
    let Some(spec) = commands::command(id) else { return };
    let enabled = app.command_enabled(spec);
    let label = tl!(spec.label);
    let mut button = egui::Button::new(label);
    let mut shortcut_str = None;
    if let Some(s) = spec.shortcut_for(crate::commands::mac_shortcuts(ui.ctx())) {
        let s_label = crate::commands::shortcut_label(ui.ctx(), s);
        button = button.shortcut_text(s_label.clone());
        shortcut_str = Some(s_label);
    }
    let mut resp = ui.add_enabled(enabled, button);
    resp.ctx.accesskit_node_builder(resp.id, |n| {
        n.set_role(Role::MenuItem);
        n.set_label(label);
        if let Some(s) = &shortcut_str {
            n.set_keyboard_shortcut(s);
        }
    });
    if !enabled && id == "print.dialog" {
        resp = resp.on_disabled_hover_text(crate::print_refused());
    }
    if resp.clicked() {
        app.run_command(id);
        ui.close();
    }
}

fn main_menu_id_key() -> egui::Id {
    egui::Id::unique("sedge_main_menu_id")
}

fn show_main_menu_button(app: &mut PdfCraftApp, ui: &mut egui::Ui, hide_menubar: bool) {
    let menu_resp = icons::button(ui, "ellipsis", BTN_SIZE, false, tl!("Main menu"));
    let popup_id = menu_resp.id.with("sedge_main_menu");
    ui.ctx().data_mut(|d| d.insert_temp(main_menu_id_key(), popup_id));
    egui::Popup::menu(&menu_resp).id(popup_id).show(|ui| {
        ui.set_min_width(220.0);
        ui.menu_button(tl!("Theme"), |ui| crate::chrome::appearance_menu(app, ui));
        if ui.button(tl!("Change defaults…")).clicked() {
            app.run_command("app.setup");
            ui.close();
        }
        if ui.add(egui::Button::selectable(app.right == Some(RightPanel::Assistant), tl!("Assistant"))).clicked() {
            let next = if app.right == Some(RightPanel::Assistant) { None } else { Some(RightPanel::Assistant) };
            app.choose_right_panel(next);
            ui.close();
        }
        if ui.button(tl!("Folio Help")).clicked() {
            app.run_command("help.guide");
            ui.close();
        }
        if app.native_menu.is_none() && !hide_menubar {
            ui.separator();
            app.show_main_menu_submenus(ui);
        }
    });
}

/// Whether the Sedge `Main menu` popup is currently open.
pub(crate) fn main_menu_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<egui::Id>(main_menu_id_key())).is_some_and(|id| egui::Popup::is_id_open(ctx, id))
}
