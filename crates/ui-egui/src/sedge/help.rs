//! Built-in searchable PDF Help window (`Dialog::Help`).

use egui::{Color32, CornerRadius, Margin, RichText, Sense, Stroke, Ui, pos2, vec2};

use crate::theme::{self, Tokens};
use crate::{Dialog, PdfCraftApp, widgets};

#[derive(Default)]
pub(crate) struct HelpState {
    pub(crate) query: String,
    pub(crate) topic: usize,
}

enum Part {
    Text(&'static str),
    Steps(&'static [&'static str]),
    Tip(&'static str),
    Items(&'static [(&'static str, &'static str)]),
}

struct Topic {
    group: &'static str,
    title: &'static str,
    action: Option<(&'static str, Dialog)>,
    body: &'static [Part],
}

use Part::{Items, Steps, Text, Tip};

const TOPICS: &[Topic] = &[
    Topic {
        group: "Basics",
        title: "Start, open, and save PDFs",
        action: None,
        body: &[
            Text(
                "Folio opens on the Start screen with quick actions for Open PDF…, Create PDF, Combine files, Preferences…, and your recent documents.",
            ),
            Steps(&[
                "Click Open PDF…, choose File › Open…, or press Ctrl+O (⌘O on macOS) to open a PDF.",
                "Click Create PDF or File › Create to turn images, text, or another document into a PDF.",
                "Press Ctrl+S (⌘S) to save changes in place, or use File › Save As… to write a new copy.",
            ]),
            Tip(
                "You can reopen documents from the last session automatically by turning on Reopen open files on launch in Change defaults… or Preferences.",
            ),
        ],
    },
    Topic {
        group: "Basics",
        title: "Tabs, split view, and recent files",
        action: None,
        body: &[
            Text(
                "Every open PDF has a tab in the title bar. Drag a tab to reorder it, or drag it toward the right side of the canvas to open Split View.",
            ),
            Steps(&[
                "Choose View › Split view (or drag a tab into the right drop target) to read two pages or two PDFs side by side.",
                "Pin frequently used folders on the Start screen with File › Pin folder to keep project directories one click away.",
                "Press Ctrl+W to close the active tab; closed tabs can be reopened from the Start screen or File › Open Recent.",
            ]),
        ],
    },
    Topic {
        group: "Basics",
        title: "Undo, redo, and revert",
        action: None,
        body: &[
            Text("Every annotation, form edit, page operation, and content edit supports full undo and redo."),
            Items(&[
                ("Undo (Ctrl+Z / ⌘Z)", "Reverses the most recent change to the active PDF."),
                ("Redo (Ctrl+Shift+Z / ⇧⌘Z)", "Re-applies an undone change."),
                ("File › Revert", "Discards all unsaved edits in the current tab and reloads the PDF from disk."),
            ]),
        ],
    },
    Topic {
        group: "Reading & Viewing",
        title: "Zoom, rotate, and page display",
        action: None,
        body: &[
            Text("Control how pages appear from the View menu or the compact navigation controls at the bottom of the navigation rail."),
            Items(&[
                ("Zoom percentage box", "Type any percentage (for example 125%) and press Enter, or use the − / + buttons."),
                ("Fit width / Fit page", "Toggle between fitting the page width and fitting one full page inside the window."),
                ("Page display menu", "Switch between Single page and Two-page view, Continuous scrolling, Show cover page, and gaps between pages."),
                ("Rotate view", "Rotates your screen view clockwise or counterclockwise without modifying the underlying PDF."),
            ]),
        ],
    },
    Topic {
        group: "Reading & Viewing",
        title: "Bookmarks, thumbnails, and navigation",
        action: None,
        body: &[
            Text("Move quickly through long documents using the navigation rail panels and the page number box."),
            Steps(&[
                "Type a physical page number or logical page label (such as iv) into the rail's page box and press Enter.",
                "Open the Bookmarks panel to jump through sections, add new bookmarks, or build bookmarks from text styles.",
                "Open the Page thumbnails panel to preview pages, jump by clicking a thumbnail, or drag pages to reorder them.",
                "Use Previous View (Ctrl+[) and Next View (Ctrl+]) to step back and forth through jumps from links and bookmarks.",
            ]),
        ],
    },
    Topic {
        group: "Reading & Viewing",
        title: "Search and advanced search",
        action: None,
        body: &[Steps(&[
            "Press Ctrl+F (⌘F) to open the in-document Find bar and step through matches with Next / Previous.",
            "Use Edit › Replace… (Ctrl+Shift+H) to search and replace editable text runs where the PDF allows modification.",
            "Press Ctrl+Shift+F (⇧⌘F) for Advanced search across all pages with clickable context snippets in the Search side panel.",
        ])],
    },
    Topic {
        group: "Reading & Viewing",
        title: "Reading colours and full screen",
        action: None,
        body: &[
            Text(
                "Preferences › Appearance › Reading colours remaps dark text onto softer paper tones (like sepia or high-contrast dark mode) while rendering, leaving the saved PDF untouched.",
            ),
            Tip(
                "Press Ctrl+L (⌘L on macOS) to enter Full Screen reading mode. By default, Esc leaves Full Screen unless disabled in Preferences for kiosk viewing.",
            ),
        ],
    },
    Topic {
        group: "Annotating & Comments",
        title: "Highlights, notes, and markup",
        action: None,
        body: &[
            Text("Select the Comment toolset from the floating quick-action bar or All Tools to mark up any PDF."),
            Items(&[
                ("Highlight, Underline, Strikeout", "Select text or drag across lines to apply coloured text markup."),
                ("Sticky note & Callout", "Attach collapsible notes or leader-line text boxes anywhere on a page."),
                ("Drawing & Shapes", "Add freehand ink strokes, rectangles, ellipses, arrows, and lines with customizable stroke width and opacity."),
            ]),
            Tip("Use Make Current Properties Default in Comment Properties so new notes and highlights inherit your preferred colour and font size."),
        ],
    },
    Topic {
        group: "Annotating & Comments",
        title: "Stamps, measurements, and replies",
        action: None,
        body: &[Items(&[
            ("Stamps", "Place standard dynamic stamps (Approved, Confidential, Draft) or create custom stamps from your own text and images."),
            ("Measure tools", "Measure distance, perimeter, and area with custom scale ratios (for architectural or engineering plans)."),
            (
                "Threaded replies & status",
                "Select any comment in the Comments panel to post replies or mark review status as Accepted, Rejected, Cancelled, or Completed.",
            ),
        ])],
    },
    Topic {
        group: "Annotating & Comments",
        title: "Filtering and summarizing comments",
        action: None,
        body: &[Steps(&[
            "Open the Comments panel from the navigation rail.",
            "Filter comments by reviewer, colour, type, or review state, or sort by page or date.",
            "Use Summarize Comments to generate a printable PDF summary report of all annotations in the document.",
        ])],
    },
    Topic {
        group: "Editing & Organizing",
        title: "Edit text and images in a PDF",
        action: None,
        body: &[Steps(&[
            "Switch to the Edit workspace in the top mode bar or pick Edit a PDF from Tools.",
            "Click any paragraph box to edit its wording, font, size, alignment, or colour directly on the page.",
            "Click an image to move, resize, replace, or delete it, or use Add Content to insert new text boxes, images, or clickable links.",
        ])],
    },
    Topic {
        group: "Editing & Organizing",
        title: "Organize, reorder, split, and extract pages",
        action: None,
        body: &[
            Text("Choose Organize Pages from All Tools or Edit › Pages to manage page structure in a full thumbnail grid."),
            Items(&[
                ("Reorder & Rotate", "Drag pages into a new order, or select one or more pages to rotate clockwise or counterclockwise."),
                (
                    "Insert & Replace",
                    "Insert blank pages or pages from another PDF, or replace selected pages while keeping existing links and bookmarks.",
                ),
                ("Split & Extract", "Split a PDF by page count, bookmarks, or size, or extract selected pages into a standalone PDF."),
            ]),
        ],
    },
    Topic {
        group: "Editing & Organizing",
        title: "Combine files and create PDFs",
        action: None,
        body: &[Steps(&[
            "Click Combine files on the Start screen (or File › Combine files…).",
            "Add multiple PDFs or images, drag them into the desired sequence, and expand individual files to exclude unwanted pages.",
            "Click Combine to merge them into a single clean PDF.",
        ])],
    },
    Topic {
        group: "Editing & Organizing",
        title: "Headers, footers, watermarks, and page boxes",
        action: None,
        body: &[Items(&[
            ("Header & Footer / Watermark / Background", "Stamp page numbers, dates, custom banners, or background tints across chosen page ranges."),
            ("Number pages…", "Assign logical page labels (i, ii, A-1) to front matter and appendices."),
            ("Crop & Page boxes", "Adjust CropBox, TrimBox, BleedBox, and ArtBox dimensions or add prepress printer marks."),
        ])],
    },
    Topic {
        group: "Forms & Signing",
        title: "Fill & Sign and saved signatures",
        action: None,
        body: &[Steps(&[
            "Click into existing interactive AcroForm fields to type, check boxes, or pick dropdown values.",
            "For flat PDFs, switch to the E-Sign mode or Sign › Fill & Sign to place text, checkmarks, crosses, dates, and initials.",
            "Draw, type, or import an image once to save your signature and initials for quick reuse across PDFs.",
        ])],
    },
    Topic {
        group: "Forms & Signing",
        title: "Prepare interactive form fields",
        action: None,
        body: &[
            Text(
                "Use Prepare a Form to add text fields, checkboxes, radio buttons, list boxes, dropdowns, push buttons, and digital signature fields.",
            ),
            Tip(
                "Open Field Properties to set validation, formatting, tooltips, and calculation scripts, or open Calculation Order to control automatic totals.",
            ),
        ],
    },
    Topic {
        group: "Forms & Signing",
        title: "Digital signatures and certificates",
        action: None,
        body: &[Steps(&[
            "Open the Signatures panel on the rail to inspect existing cryptographic signatures and certificate trust chains.",
            "Choose Sign › Digitally sign or Certify to apply a PKCS#12 (.pfx / .p12) or OS keychain certificate with a visible signature appearance or MDP lock.",
        ])],
    },
    Topic {
        group: "OCR, Redaction & Security",
        title: "Recognize text (OCR) and enhance scans",
        action: None,
        body: &[Steps(&[
            "Open Scan & OCR from All Tools to turn scanned page images into searchable, selectable PDF text.",
            "Use Enhance scanned file or Enhance camera image to deskew and clean photographed pages before running OCR.",
            "Review low-confidence suspects side by side in the OCR Verify workspace.",
        ])],
    },
    Topic {
        group: "OCR, Redaction & Security",
        title: "Permanently redact sensitive content",
        action: None,
        body: &[Steps(&[
            "Choose Redact a PDF from Tools and drag across text or areas (or use Find text and redact) to mark sensitive items.",
            "Click Apply Redactions to permanently strip underlying text, graphics, and overlapping objects — this cannot be undone after saving.",
            "Optionally run Remove Hidden Information to strip metadata, hidden layers, comments, or embedded scripts before sharing.",
        ])],
    },
    Topic {
        group: "OCR, Redaction & Security",
        title: "Passwords, permissions, and sanitize",
        action: None,
        body: &[Items(&[
            (
                "File › Protect › Protect with password…",
                "Set an open password and/or permissions password (controlling printing, copying, or editing) with AES encryption.",
            ),
            ("File › Protect › Remove security", "Strips encryption once unlocked so anyone can open the PDF freely."),
            ("Sanitize document", "Removes potentially sensitive non-visible data across bookmarks, attachments, XMP metadata, and hidden streams."),
        ])],
    },
    Topic {
        group: "OCR, Redaction & Security",
        title: "Optimize file size, PDF/A, and compare files",
        action: None,
        body: &[Items(&[
            (
                "Reduce file size / Optimize PDF",
                "Downsample images, deduplicate fonts, and compress streams, or inspect byte breakdown in Audit Space Usage.",
            ),
            ("Standards › PDF/A", "Check archival PDF/A conformance or convert a document for long-term preservation."),
            ("Compare files", "Compare two versions of a PDF side by side and review detected text and visual differences."),
        ])],
    },
    Topic {
        group: "Workspace & Themes",
        title: "Sedge palettes and Light / Dark mode",
        action: Some(("Open Change Defaults…", Dialog::Setup)),
        body: &[
            Text(
                "Folio ships with 12 Sedge color palettes (Sedge, Birch, Blossom, Driftwood, Dusk, Ember, Lantern, Meadow, Midnight, Moss, Sky, and Slate), each supporting Light and Dark appearance.",
            ),
            Items(&[
                ("Palette button (top bar)", "Hover any palette to see a live miniature Folio preview; click to switch immediately."),
                ("Theme button (top bar)", "Left-click to cycle System / Light / Dark; right-click for the quick menu."),
                ("Edit › Change defaults…", "Revisit the first-run welcome sheet at any time to adjust palette, defaults, and author identity."),
            ]),
        ],
    },
    Topic {
        group: "Workspace & Themes",
        title: "Customizing the navigation rail and panels",
        action: None,
        body: &[
            Text("Tailor which inspection panels appear on the navigation rail and where panes dock."),
            Steps(&[
                "Click the Dock Left / Dock Right icon at the bottom of the navigation rail to move it to either side of the window.",
                "Open Preferences › General & Interface › Navigation rail buttons to reorder panel buttons or hide the ones you rarely use.",
                "Choose View › Reset workspace layout if you ever want to restore the default panel positions and widths.",
            ]),
        ],
    },
    Topic {
        group: "Workspace & Themes",
        title: "Interface size and HiDPI scaling",
        action: None,
        body: &[
            Text(
                "Preferences › General & Interface › Interface size lets you keep Auto (following your display and system text scale) or pin any explicit UI scale from 75% to 300%.",
            ),
            Tip(
                "PDF pages always rasterize at your display's full physical pixel density so text and line art stay sharp even when you adjust the UI chrome scale.",
            ),
        ],
    },
    Topic {
        group: "Shortcuts & Tips",
        title: "Essential keyboard shortcuts",
        action: Some(("Open Keyboard Shortcuts", Dialog::Shortcuts)),
        body: &[Items(&[
            ("Ctrl+O / Ctrl+S", "Open PDF / Save active PDF."),
            ("Ctrl+F / Ctrl+Shift+F", "Find in current PDF / Advanced search across the document."),
            ("Ctrl++ / Ctrl+− / Ctrl+0 / Ctrl+1 / Ctrl+2", "Zoom in, zoom out, page level, 100% actual size, fit width."),
            ("Ctrl+[ / Ctrl+]", "Previous view / Next view in navigation history."),
            ("F4 / F8 / F9", "Toggle side panel / Toggle hidden interface / Focus tools search."),
        ])],
    },
];

/// Indices of topics matching `query` (case-insensitive substring match for every whitespace word).
pub(crate) fn matching_topics(query: &str) -> Vec<usize> {
    TOPICS.iter().enumerate().filter(|(_, t)| topic_matches(t, query)).map(|(i, _)| i).collect()
}

fn topic_matches(t: &Topic, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let mut haystack = format!("{} {}", tl!(t.group), tl!(t.title)).to_lowercase();
    for part in t.body {
        haystack.push(' ');
        match part {
            Text(s) | Tip(s) => haystack.push_str(&tl!(s).to_lowercase()),
            Steps(steps) => {
                for s in *steps {
                    haystack.push_str(&tl!(s).to_lowercase());
                    haystack.push(' ');
                }
            }
            Items(items) => {
                for (a, b) in *items {
                    haystack.push_str(&tl!(a).to_lowercase());
                    haystack.push(' ');
                    haystack.push_str(&tl!(b).to_lowercase());
                    haystack.push(' ');
                }
            }
        }
    }
    q.split_whitespace().all(|word| haystack.contains(word))
}

/// Draw `Dialog::Help`. Returns `(close_dialog, optional_next_dialog)`.
pub(crate) fn show(app: &mut PdfCraftApp, ui: &mut Ui) -> (bool, Option<Dialog>) {
    let t = Tokens::get(ui.ctx());
    let mut close = false;
    let mut next: Option<Dialog> = None;
    ui.horizontal(|ui| {
        widgets::folio_mark(ui, 28.0);
        ui.add_space(4.0);
        ui.label(RichText::new(tl!("Folio Help")).font(theme::display(22.0)).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::pill_button(ui, tl!("Close"), true).clicked() {
                close = true;
            }
        });
    });
    ui.add_space(10.0);

    let matches = matching_topics(&app.help_state.query);
    if !matches.is_empty() && !matches.contains(&app.help_state.topic) {
        app.help_state.topic = matches[0];
    }

    let body_h = (ui.ctx().content_rect().height() * 0.65).clamp(320.0, 560.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        draw_topic_list(ui, &t, &mut app.help_state, &matches, body_h);
        let (div_rect, _) = ui.allocate_exact_size(vec2(1.0, body_h), Sense::hover());
        ui.painter().vline(div_rect.center().x, div_rect.y_range(), Stroke::new(1.0, t.divider));
        let shown = matches.contains(&app.help_state.topic).then_some(app.help_state.topic);
        next = draw_article(ui, &t, shown, body_h);
    });
    (close, next)
}

fn draw_topic_list(ui: &mut Ui, t: &Tokens, st: &mut HelpState, matches: &[usize], height: f32) {
    ui.vertical(|ui| {
        ui.set_width(236.0);
        ui.horizontal(|ui| {
            let clear_w = if st.query.is_empty() { 0.0 } else { 24.0 };
            let edit = egui::TextEdit::singleline(&mut st.query)
                .id(egui::Id::unique("sedge.help.search"))
                .hint_text(tl!("Search help…"))
                .desired_width((ui.available_width() - clear_w - 8.0).max(120.0))
                .margin(Margin::symmetric(8, 5));
            ui.add(edit).accessible_name(tl!("Search help"));
            if !st.query.is_empty() && crate::icons::button(ui, "x", 22.0, false, tl!("Clear search")).clicked() {
                st.query.clear();
            }
        });
        ui.add_space(8.0);
        let list_h = (height - 38.0).max(120.0);
        egui::ScrollArea::vertical().id_salt("sedge.help.list").max_height(list_h).min_scrolled_height(list_h).auto_shrink([false, false]).show(
            ui,
            |ui| {
                ui.set_width(222.0);
                if matches.is_empty() {
                    ui.label(RichText::new(tl!("No matching topics.")).font(theme::regular(12.5)).color(t.text_muted));
                    return;
                }
                let mut current_group = "";
                for &idx in matches {
                    let topic = &TOPICS[idx];
                    if topic.group != current_group {
                        if !current_group.is_empty() {
                            ui.add_space(6.0);
                        }
                        current_group = topic.group;
                        ui.label(RichText::new(tl!(current_group)).font(theme::semibold(11.0)).color(t.text_muted));
                        ui.add_space(2.0);
                    }
                    let on = st.topic == idx;
                    let title = tl!(topic.title);
                    let w = ui.available_width();
                    let galley = ui.painter().layout(title.to_owned(), theme::regular(12.5), if on { t.accent_text } else { t.text }, w - 16.0);
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, (galley.size().y + 10.0).max(26.0)), Sense::click());
                    if on {
                        ui.painter().rect_filled(rect, CornerRadius::same(t.radius), t.accent_soft);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(t.radius), t.hover);
                    }
                    ui.painter().galley(pos2(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0), galley, t.text);
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, title));
                    if theme::hand(resp).clicked() {
                        st.topic = idx;
                    }
                }
            },
        );
    });
}

fn draw_article(ui: &mut Ui, t: &Tokens, idx: Option<usize>, height: f32) -> Option<Dialog> {
    let mut next: Option<Dialog> = None;
    ui.vertical(|ui| {
        ui.set_width(ui.available_width().max(300.0));
        let Some(i) = idx else {
            ui.label(RichText::new(tl!("Try a different search keyword.")).font(theme::regular(13.0)).color(t.text_muted));
            return;
        };
        let topic = &TOPICS[i];
        egui::ScrollArea::vertical()
            .id_salt(("sedge.help.article", i))
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width((ui.available_width() - 12.0).max(280.0));
                ui.label(RichText::new(tl!(topic.group)).font(theme::medium(11.5)).color(t.text_muted));
                ui.label(RichText::new(tl!(topic.title)).font(theme::semibold(18.0)).color(t.text));
                ui.add_space(8.0);
                for part in topic.body {
                    draw_part(ui, t, part);
                    ui.add_space(8.0);
                }
                if let Some((btn_label, target)) = topic.action {
                    ui.add_space(4.0);
                    if widgets::pill_button(ui, tl!(btn_label), false).clicked() {
                        next = Some(target);
                    }
                }
            });
    });
    next
}

fn draw_part(ui: &mut Ui, t: &Tokens, part: &Part) {
    match part {
        Text(s) => {
            ui.add(egui::Label::new(RichText::new(tl!(s)).font(theme::regular(13.0)).color(t.text)).wrap());
        }
        Steps(steps) => {
            for (n, s) in steps.iter().enumerate() {
                ui.horizontal_top(|ui| {
                    let (badge, _) = ui.allocate_exact_size(vec2(22.0, 20.0), Sense::hover());
                    ui.painter().circle_filled(badge.center(), 9.0, t.accent);
                    ui.painter().text(badge.center(), egui::Align2::CENTER_CENTER, (n + 1).to_string(), theme::semibold(11.0), Color32::WHITE);
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(tl!(s)).font(theme::regular(13.0)).color(t.text)).wrap());
                });
                ui.add_space(4.0);
            }
        }
        Items(items) => {
            for (name, desc) in *items {
                ui.add(egui::Label::new(RichText::new(tl!(name)).font(theme::semibold(13.0)).color(t.text)).wrap());
                ui.add(egui::Label::new(RichText::new(tl!(desc)).font(theme::regular(12.5)).color(t.text_muted)).wrap());
                ui.add_space(6.0);
            }
        }
        Tip(s) => {
            egui::Frame::new()
                .fill(t.accent_soft)
                .stroke(Stroke::new(1.0, t.border))
                .corner_radius(CornerRadius::same(t.radius))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(tl!(s)).font(theme::regular(12.5)).color(t.text)).wrap());
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Dialog, PdfCraftApp};

    #[test]
    fn help_command_opens_help_dialog() {
        let mut app = PdfCraftApp::new();
        assert!(app.execute("help.guide"));
        assert_eq!(app.dialog, Some(Dialog::Help));
    }

    #[test]
    fn all_help_topics_have_titles_and_bodies() {
        assert!(!TOPICS.is_empty());
        for t in TOPICS {
            assert!(!t.group.is_empty());
            assert!(!t.title.is_empty());
            assert!(!t.body.is_empty());
        }
    }

    #[test]
    fn help_search_filters_topics_across_words() {
        assert_eq!(matching_topics("").len(), TOPICS.len());
        let ocr = matching_topics("ocr scan");
        assert!(!ocr.is_empty());
        assert!(ocr.len() < TOPICS.len());
        assert!(ocr.iter().any(|&i| TOPICS[i].title.contains("OCR")));
        assert!(matching_topics("definitelynotafoliokeyword").is_empty());
    }

    #[test]
    fn help_dialog_renders_and_closes_cleanly() {
        use egui_kittest::kittest::Queryable;
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1000.0, 760.0)).build_eframe(|_cc| {
            let mut app = PdfCraftApp::new();
            assert!(app.execute("help.guide"));
            app
        });
        h.run_steps(3);
        assert_eq!(h.state().dialog, Some(Dialog::Help));
        for idx in 0..TOPICS.len() {
            h.state_mut().help_state.topic = idx;
            h.run();
        }
        h.get_by_label("Close").click();
        h.run_steps(2);
        assert_eq!(h.state().dialog, None);
    }
}
