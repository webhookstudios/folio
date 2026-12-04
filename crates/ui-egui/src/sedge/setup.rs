//! First-run Setup and Change Defaults modal (`Dialog::Setup`).
//!
//! Covers interface language, Sedge color palette, Light / Dark appearance, panel & rail docking,
//! PDF opening defaults, and author name for comments. Every choice applies immediately.

use egui::{Color32, CornerRadius, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use crate::PdfCraftApp;
use crate::canvas::{Fit, PageLayout};
use crate::dialogs::preferences::{picker_text_is_drawable, segmented_pill_choice, toggle_pill_query};
use crate::side_panels::ToolsSide;
use crate::theme::{self, SEDGE_THEMES, ThemePreference, Tokens};
use crate::units::Unit;
use crate::widgets;

/// Shows the Setup / Change defaults dialog contents. Returns `true` when Done is clicked.
pub(crate) fn show(app: &mut PdfCraftApp, ui: &mut Ui) -> bool {
    let t = Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        widgets::folio_mark(ui, 36.0);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(tl!("Welcome to Folio")).font(theme::display(24.0)).color(t.text));
            ui.label(
                RichText::new(tl!(
                    "Pick how Folio looks and how PDFs open. You can change all of this later from Edit › Change defaults… or Preferences."
                ))
                .font(theme::regular(12.5))
                .color(t.text_muted),
            );
        });
    });
    ui.add_space(12.0);
    let max_h = (ui.ctx().content_rect().height() - 220.0).max(200.0);
    ui.scope(|ui| {
        ui.spacing_mut().scroll.floating = false;
        ui.spacing_mut().scroll.bar_inner_margin = 14.0;
        ui.spacing_mut().scroll.bar_outer_margin = 2.0;
        egui::ScrollArea::vertical().id_salt("sedge.setup.body").max_height(max_h).min_scrolled_height(max_h).auto_shrink([false, false]).show(
            ui,
            |ui| {
                ui.set_width(ui.available_width().max(320.0));
                section_language(app, ui, &t);
                ui.add_space(12.0);
                section_palettes(app, ui, &t);
                ui.add_space(12.0);
                section_appearance(app, ui, &t);
                ui.add_space(12.0);
                section_workspace(app, ui, &t);
                ui.add_space(12.0);
                section_opening(app, ui, &t);
                ui.add_space(12.0);
                section_identity(app, ui, &t);
            },
        );
    });
    ui.add_space(12.0);
    let mut done = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(tl!("Changes apply as you pick them.")).font(theme::regular(12.0)).color(t.text_muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::pill_button(ui, tl!("Done"), true).clicked() {
                done = true;
            }
        });
    });
    done
}

fn section_heading(ui: &mut Ui, t: &Tokens, title: &str) -> egui::Response {
    let resp = ui.label(RichText::new(title).font(theme::semibold(14.0)).color(t.text));
    ui.add_space(4.0);
    resp
}

fn section_language(app: &mut PdfCraftApp, ui: &mut Ui, t: &Tokens) {
    let lang_heading = section_heading(ui, t, tl!("Language"));
    let drawable = |text: &str| picker_text_is_drawable(ui, text);
    let selected =
        crate::i18n::Lang::from_code(&app.language).map_or_else(|| tl!("Auto (system)").to_owned(), |l| l.picker_name(drawable).to_owned());
    let picker: Vec<_> =
        crate::i18n::Lang::for_picker_by(|l| l.picker_name(drawable)).into_iter().map(|l| (l.code().to_owned(), l.picker_name(drawable))).collect();
    let before = app.language.clone();
    craft_ui::ComboBox::from_id_salt("sedge.setup.language")
        .selected_text(selected)
        .width(240.0)
        .show_ui(ui, |ui| {
            if ui.selectable_value(&mut app.language, crate::i18n::AUTO.to_owned(), tl!("Auto (system)")).clicked() {
                ui.close();
            }
            for (code, name) in &picker {
                if ui.selectable_value(&mut app.language, code.clone(), *name).clicked() {
                    ui.close();
                }
            }
        })
        .response
        .labelled_by(lang_heading.id);
    if app.language != before {
        crate::i18n::set_current(crate::i18n::Lang::from_pref(&app.language));
    }
}

fn section_palettes(app: &mut PdfCraftApp, ui: &mut Ui, t: &Tokens) {
    section_heading(ui, t, tl!("Color palette"));
    let (cols, gap, card_h) = (4usize, 8.0, 74.0);
    let card_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(80.0);
    let mut picked: Option<&'static str> = None;
    for chunk in SEDGE_THEMES.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (id, label, _) in chunk {
                let on = app.palette == *id;
                let (rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
                paint_palette_card(ui, rect, t, id, tl!(label), on, resp.hovered());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, tl!(label)));
                if theme::hand(resp).clicked() {
                    picked = Some(*id);
                }
            }
        });
        ui.add_space(gap);
    }
    if let Some(id) = picked {
        app.set_palette(id);
    }
}

fn paint_palette_card(ui: &Ui, rect: Rect, t: &Tokens, id: &str, label: &str, on: bool, hovered: bool) {
    let sw = Tokens::for_palette(t.kind, id);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(t.radius), sw.card);
    let art = Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(rect.width() - 12.0, rect.height() - 28.0));
    p.rect_filled(art, 4.0, sw.chrome);
    let (side, rest) = art.split_left_right_at_fraction(0.28);
    p.rect_filled(side.shrink(2.5), 2.0, sw.panel);
    p.rect_filled(rest.shrink(2.5), 2.0, sw.pasteboard);
    let page = Rect::from_center_size(rest.shrink(3.0).center(), vec2(rest.width() * 0.42, (rest.height() - 10.0).max(8.0)));
    p.rect_filled(page, 1.0, Color32::WHITE);
    p.rect_filled(Rect::from_min_size(art.right_top() + vec2(-18.0, 4.0), vec2(12.0, 5.0)), 2.0, sw.accent);
    p.rect_filled(Rect::from_min_size(side.min + vec2(5.0, 7.0), vec2((side.width() - 10.0).max(4.0), 3.0)), 1.0, sw.text);
    p.text(rect.center_bottom() - vec2(0.0, 11.0), egui::Align2::CENTER_CENTER, label, theme::medium(11.5), t.text);
    let stroke = if on {
        Stroke::new(2.0, t.accent)
    } else if hovered {
        Stroke::new(1.0, t.text_muted)
    } else {
        Stroke::new(1.0, t.border)
    };
    p.rect_stroke(rect, CornerRadius::same(t.radius), stroke, egui::StrokeKind::Inside);
}

fn section_appearance(app: &mut PdfCraftApp, ui: &mut Ui, t: &Tokens) {
    section_heading(ui, t, tl!("Light / Dark"));
    let choices = [(ThemePreference::System, tl!("Follow the system")), (ThemePreference::Light, tl!("Light")), (ThemePreference::Dark, tl!("Dark"))];
    let gap = 8.0;
    let w = ((ui.available_width() - gap * 2.0) / 3.0).floor().max(100.0);
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (idx, (pref, label)) in choices.iter().enumerate() {
            let on = app.theme_preference == *pref;
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
            paint_mode_card(ui, rect, t, idx, label, on, resp.hovered());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, *label));
            if theme::hand(resp).clicked() {
                picked = Some(*pref);
            }
        }
    });
    if let Some(pref) = picked {
        app.set_theme_preference(pref);
    }
}

fn paint_mode_card(ui: &Ui, rect: Rect, t: &Tokens, kind_idx: usize, label: &str, on: bool, hovered: bool) {
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(t.radius), if on { t.accent_soft } else { t.field });
    let swatch = Rect::from_min_size(rect.min + vec2(10.0, 12.0), vec2(32.0, 22.0));
    let (light, dark) = (Color32::from_gray(236), Color32::from_gray(38));
    match kind_idx {
        0 => {
            let (l, r) = swatch.split_left_right_at_fraction(0.5);
            p.rect_filled(l, 2.0, light);
            p.rect_filled(r, 2.0, dark);
        }
        1 => {
            p.rect_filled(swatch, 3.0, light);
        }
        _ => {
            p.rect_filled(swatch, 3.0, dark);
        }
    }
    p.rect_stroke(swatch, 3.0, Stroke::new(1.0, t.border), egui::StrokeKind::Outside);
    p.text(pos2(swatch.right() + 10.0, rect.center().y), egui::Align2::LEFT_CENTER, label, theme::medium(12.5), t.text);
    let stroke = if on {
        Stroke::new(2.0, t.accent)
    } else if hovered {
        Stroke::new(1.0, t.text_muted)
    } else {
        Stroke::new(1.0, t.border)
    };
    p.rect_stroke(rect, CornerRadius::same(t.radius), stroke, egui::StrokeKind::Inside);
}

fn section_workspace(app: &mut PdfCraftApp, ui: &mut Ui, t: &Tokens) {
    section_heading(ui, t, tl!("Workspace layout"));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
        ui.label(RichText::new(tl!("Tools panel side")).color(t.text_muted));
        segmented_pill_choice(ui, t, &mut app.side_panels.tools_side, &[(ToolsSide::Left, tl!("Left")), (ToolsSide::Right, tl!("Right"))]);
        ui.add_space(8.0);
        ui.label(RichText::new(tl!("Navigation rail side")).color(t.text_muted));
        segmented_pill_choice(ui, t, &mut app.side_panels.rail_side, &[(ToolsSide::Left, tl!("Left")), (ToolsSide::Right, tl!("Right"))]);
    });
}

fn section_opening(app: &mut PdfCraftApp, ui: &mut Ui, t: &Tokens) {
    section_heading(ui, t, tl!("Opening PDFs"));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        ui.label(RichText::new(tl!("Default workspace")).color(t.text_muted));
        segmented_pill_choice(
            ui,
            t,
            &mut app.default_mode,
            &[
                (crate::Mode::AllTools, tl!("All tools")),
                (crate::Mode::Read, tl!("Read")),
                (crate::Mode::Edit, tl!("Edit")),
                (crate::Mode::Convert, tl!("Convert")),
                (crate::Mode::Sign, tl!("E-Sign")),
            ],
        );
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        ui.label(RichText::new(tl!("Default page display")).color(t.text_muted));
        segmented_pill_choice(
            ui,
            t,
            &mut app.view_defaults.layout,
            &[(PageLayout::Single, tl!("Single page")), (PageLayout::TwoUp, tl!("Two-page view"))],
        );
        let _ = toggle_pill_query(ui, t, &mut app.view_defaults.continuous, tl!("Continuous scrolling"), "");
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        ui.label(RichText::new(tl!("Default zoom")).color(t.text_muted));
        segmented_pill_choice(
            ui,
            t,
            &mut app.view_defaults.fit,
            &[(Fit::Width, tl!("Fit to width")), (Fit::Page, tl!("Zoom to page level")), (Fit::None, tl!("Custom"))],
        );
        let mut percent = app.view_defaults.zoom * 100.0;
        if ui.add(egui::DragValue::new(&mut percent).range(8.0..=6400.0).max_decimals(0).suffix("%")).changed() {
            (app.view_defaults.fit, app.view_defaults.zoom) = (Fit::None, percent / 100.0);
        }
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        ui.label(RichText::new(tl!("Units")).color(t.text_muted));
        segmented_pill_choice(
            ui,
            t,
            &mut app.units,
            &[
                (Unit::Inches, Unit::Inches.label()),
                (Unit::Millimetres, Unit::Millimetres.label()),
                (Unit::Centimetres, Unit::Centimetres.label()),
                (Unit::Points, Unit::Points.label()),
            ],
        );
    });
    #[cfg(not(target_arch = "wasm32"))]
    {
        ui.add_space(6.0);
        ui.add(widgets::checkbox(&mut app.reopen_last_session, tl!("Reopen open files on launch")));
        ui.add(widgets::checkbox(&mut app.restore_last_view, tl!("Restore last page and zoom when reopening a PDF")));
    }
}

fn section_identity(app: &mut PdfCraftApp, ui: &mut Ui, t: &Tokens) {
    section_heading(ui, t, tl!("You"));
    ui.label(RichText::new(tl!("Your name signs your comments and annotations.")).font(theme::regular(12.0)).color(t.text_muted));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let label = ui.label(tl!("Author name"));
        ui.add(widgets::line(&mut app.comment_prefs.author).desired_width(260.0).char_limit(crate::MAX_AUTHOR_CHARS)).labelled_by(label.id);
    });
}

#[cfg(test)]
mod tests {
    use crate::{Dialog, PdfCraftApp};

    #[test]
    fn setup_command_opens_setup_and_marks_done() {
        let mut app = PdfCraftApp::new();
        assert!(!app.setup_done);
        assert!(app.execute("app.setup"));
        assert!(app.setup_done);
        assert_eq!(app.dialog, Some(Dialog::Setup));
    }

    #[test]
    fn first_run_setup_opens_only_once_and_persists() {
        let mut app = PdfCraftApp::new();
        app.enable_first_run_setup();
        assert_eq!(app.dialog, Some(Dialog::Setup));
        assert!(app.setup_done);

        // Saving and restoring keeps setup_done = true so Setup does not auto-open again.
        let saved = app.persist();
        let mut restored = PdfCraftApp::new();
        restored.restore(&saved);
        assert!(restored.setup_done);
        restored.enable_first_run_setup();
        assert_eq!(restored.dialog, None);
    }

    #[test]
    fn setup_dialog_renders_and_closes_via_done() {
        use egui_kittest::kittest::Queryable;
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1000.0, 760.0)).build_eframe(|_cc| {
            let mut app = PdfCraftApp::new();
            app.enable_first_run_setup();
            app
        });
        h.run_steps(4);
        assert_eq!(h.state().dialog, Some(Dialog::Setup));
        h.get_by_label("Done").click();
        h.run_steps(3);
        assert_eq!(h.state().dialog, None);
    }
}
