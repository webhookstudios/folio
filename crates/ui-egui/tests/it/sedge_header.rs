use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use folio_ui_egui::{MIN_WINDOW_SIZE, Mode, PdfCraftApp};

const PDF: &[u8] = include_bytes!("../data/form.pdf");

fn open_harness(size: egui::Vec2) -> Harness<'static, PdfCraftApp> {
    let mut h = Harness::builder().with_size(size).build_eframe(|_cc| {
        let mut app = PdfCraftApp::new();
        app.set_option("language", "en").unwrap();
        app.open_bytes("sample.pdf", None, PDF.to_vec()).unwrap();
        app
    });
    h.run_steps(8);
    h
}

#[test]
fn header_shows_status_export_main_menu_and_undo_reverts_edit() {
    let mut h = open_harness(egui::vec2(1400.0, 900.0));

    assert!(h.query_by_role_and_label(Role::Button, "Not saved").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Export…").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Main menu").is_some());
    assert!(h.query_by_label_contains("Save (").is_some());
    assert!(h.query_by_label_contains("Print (").is_some());
    assert!(h.query_by_label_contains("Redo (").is_some());
    assert!(h.get_by_label_contains("Undo (").accesskit_node().is_disabled());

    assert!(h.state_mut().execute("page.rotate"));
    h.run_steps(4);
    assert!(h.query_by_role_and_label(Role::Button, "Edited").is_some());
    let undo = h.get_by_label_contains("Undo (");
    assert!(!undo.accesskit_node().is_disabled());
    undo.click();
    h.run_steps(4);

    assert!(h.query_by_role_and_label(Role::Button, "Not saved").is_some());
    let id = h.state().views[0].id;
    assert_eq!(h.state().session.get(id).unwrap().info.pages[0].rotation, 0);
}

#[test]
fn export_button_opens_export_menu() {
    let mut h = open_harness(egui::vec2(1400.0, 900.0));
    h.get_by_role_and_label(Role::Button, "Export…").click();
    h.run_steps(2);
    assert!(h.query_by_role_and_label(Role::MenuItem, "Export to Word…").is_some());
    assert!(h.query_by_role_and_label(Role::MenuItem, "Save as…").is_some());
    assert!(h.query_by_role_and_label(Role::MenuItem, "Print…").is_some());
}

#[test]
fn segmented_modes_switch_and_update_contextual_tools() {
    let mut h = open_harness(egui::vec2(1400.0, 900.0));
    assert!(h.query_by_role_and_label(Role::Button, "Toolbar: Organize pages").is_some());

    h.get_by_role_and_label(Role::Button, "Edit").click();
    h.run_steps(2);
    assert_eq!(h.state().mode, Mode::Edit);
    assert!(h.query_by_role_and_label(Role::Button, "Toolbar: Add text").is_some());

    h.get_by_role_and_label(Role::Button, "Convert").click();
    h.run_steps(2);
    assert_eq!(h.state().mode, Mode::Convert);
    assert!(h.query_by_role_and_label(Role::Button, "Toolbar: Export to Word…").is_some());

    h.get_by_role_and_label(Role::Button, "E-Sign").click();
    h.run_steps(2);
    assert_eq!(h.state().mode, Mode::Sign);
    assert!(h.query_by_role_and_label(Role::Button, "Toolbar: Fill & Sign: checkmark").is_some());

    h.get_by_role_and_label(Role::Button, "All tools").click();
    h.run_steps(2);
    assert_eq!(h.state().mode, Mode::AllTools);
    assert!(h.query_by_role_and_label(Role::Button, "Toolbar: Organize pages").is_some());
}

#[test]
fn header_and_mode_switcher_adapt_at_narrow_and_medium_widths() {
    let narrow = open_harness(egui::vec2(MIN_WINDOW_SIZE[0], MIN_WINDOW_SIZE[1]));
    assert!(narrow.query_by_role_and_label(Role::Button, "Main menu").is_some());
    assert!(narrow.query_by_role_and_label(Role::Button, "Export…").is_some());
    assert!(narrow.query_by_label_contains("Save (").is_some());
    assert!(narrow.query_by_role_and_label(Role::Button, "Find tools and commands").is_some());

    let medium = open_harness(egui::vec2(700.0, 900.0));
    assert!(medium.query_by_role_and_label(Role::Button, "Edit").is_some());
    assert!(medium.query_by_role_and_label(Role::Button, "Convert").is_some());
    assert!(medium.query_by_role_and_label(Role::Button, "Main menu").is_some());
    assert!(medium.query_by_role_and_label(Role::Button, "Export…").is_some());
}
