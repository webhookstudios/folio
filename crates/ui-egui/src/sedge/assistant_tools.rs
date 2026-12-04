//! PDF-native tools exposed to the AI Assistant: read PDF text & structure, search across pages,
//! audit accessibility, and apply approved proposals atomically as a single undo step.

use pdfcraft_engine::{Edit, FieldValue, FormFieldKind, LabelStyle, Markup, NewAnnotation, NoteIcon, Shape, Style, a11y};
use pdfcraft_render::{OutlineItem, PageText, RenderConfig, RenderRequest};
use serde_json::{Value, json};

use crate::PdfCraftApp;

const MAX_READ_BYTES: usize = 100_000;

/// Tool schemas in Anthropic Messages format (`assistant.rs` translates them for OpenAI-compatible APIs).
pub(crate) fn tools_schema() -> Value {
    json!([
        {
            "name": "read_document",
            "description": "Reads metadata, outline bookmarks, form fields, existing comments, and extracted text for a page range of the active PDF. Call this before commenting on or changing the PDF.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "from_page": {"type": "integer", "description": "First 1-based page number to read (default 1)."},
                    "to_page": {"type": "integer", "description": "Last 1-based page number to read (default 20)."}
                },
                "additionalProperties": false
            }
        },
        {
            "name": "search_document",
            "description": "Searches text across all pages of the active PDF and returns matching 1-based page numbers with context snippets.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Text to search for."},
                    "case_sensitive": {"type": "boolean", "description": "Match exact letter case (default false)."},
                    "max_matches": {"type": "integer", "description": "Maximum matches to return (default 30)."}
                },
                "required": ["query"],
                "additionalProperties": false
            }
        },
        {
            "name": "check_accessibility",
            "description": "Runs Folio's PDF/UA & WCAG accessibility checker on the active PDF and returns failed/manual rules, findings, and figure object IDs (so missing alt text can be fixed with set_alt_text).",
            "input_schema": {"type": "object", "properties": {}, "additionalProperties": false}
        },
        {
            "name": "propose_changes",
            "description": "Proposes PDF changes for user approval (unless auto-apply is enabled). Each change has a plain-language explanation and ordered steps.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "summary": {"type": "string", "description": "One concise sentence describing the proposal."},
                    "changes": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "explanation": {"type": "string", "description": "Plain-language explanation of what this change does and why."},
                                "steps": {
                                    "type": "array",
                                    "items": {
                                        "type": "object",
                                        "properties": {
                                            "action": {
                                                "type": "string",
                                                "description": "One of: add_note, highlight_text, reply_comment, add_bookmark, set_properties, fill_field, rotate_pages, delete_pages, insert_blank_page, number_pages, set_alt_text, auto_tag_text, edit_text_block."
                                            },
                                            "params": {"type": "object"}
                                        },
                                        "required": ["action"]
                                    }
                                }
                            },
                            "required": ["explanation", "steps"]
                        }
                    }
                },
                "required": ["summary", "changes"],
                "additionalProperties": false
            }
        }
    ])
}

/// Runs a non-mutating inspection tool (`read_document`, `search_document`, `check_accessibility`).
pub(crate) fn run_read_tool(app: &PdfCraftApp, name: &str, input: &Value) -> Result<String, String> {
    match name {
        "read_document" => read_document(app, input),
        "search_document" => search_document(app, input),
        "check_accessibility" => check_accessibility(app),
        other => Err(format!("unknown tool {other}")),
    }
}

fn page_text_of(doc: &pdfcraft_engine::Document, page: usize) -> Option<std::sync::Arc<PageText>> {
    let mut renderer = pdfcraft_render::PageRenderer::new(doc.bytes.clone(), RenderConfig::default());
    let out = renderer.render(RenderRequest { page, kind: pdfcraft_render::RequestKind::Text, scale: 1.0, ..Default::default() });
    out.text
}

fn read_document(app: &PdfCraftApp, input: &Value) -> Result<String, String> {
    let Some((_, id)) = app.active_ids() else { return Err("no PDF document is open".to_owned()) };
    let Some(doc) = app.session.get(id) else { return Err("active PDF could not be read".to_owned()) };
    let total = doc.info.pages.len();
    let from = input.get("from_page").and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
    let to = input.get("to_page").and_then(Value::as_u64).unwrap_or(20).max(from as u64) as usize;
    let start_idx = from.saturating_sub(1).min(total);
    let end_idx = to.min(total);

    let mut out = format!("File: {}\nPages: {total}\nTagged: {}\n", doc.name, doc.info.tagged);
    append_metadata(&mut out, &doc.info);
    append_outline(&mut out, &doc.info.outline);
    append_fields(&mut out, &doc.form);
    append_comments(&mut out, &doc.info.annotations);

    out.push_str("\n--- Page Text ---\n");
    for p in start_idx..end_idx {
        let label = doc.info.pages.get(p).map_or_else(|| (p + 1).to_string(), |info| info.label.clone());
        let text = page_text_of(doc, p).map(|pt| pt.plain_text()).unwrap_or_default();
        out.push_str(&format!("\n[Page {} (label {})]\n", p + 1, label));
        if text.trim().is_empty() {
            out.push_str("(no extractable text)\n");
        } else {
            out.push_str(&text);
            out.push('\n');
        }
        if out.len() >= MAX_READ_BYTES {
            break;
        }
    }
    if out.len() > MAX_READ_BYTES {
        let mut cut = MAX_READ_BYTES;
        while !out.is_char_boundary(cut) {
            cut = cut.saturating_sub(1);
        }
        out.truncate(cut);
        out.push_str("\n[truncated — call read_document with a later page range to read more]");
    }
    Ok(out)
}

fn append_metadata(out: &mut String, info: &pdfcraft_render::DocInfo) {
    for (label, val) in [
        ("Title", info.title.as_deref()),
        ("Author", info.author.as_deref()),
        ("Subject", info.subject.as_deref()),
        ("Keywords", info.keywords.as_deref()),
    ] {
        if let Some(v) = val.filter(|s| !s.trim().is_empty()) {
            out.push_str(&format!("{label}: {v}\n"));
        }
    }
}

fn append_outline(out: &mut String, items: &[OutlineItem]) {
    if items.is_empty() {
        return;
    }
    out.push_str("\n--- Bookmarks ---\n");
    fn walk(out: &mut String, items: &[OutlineItem], depth: usize, left: &mut usize) {
        for item in items {
            if *left == 0 {
                return;
            }
            *left -= 1;
            let indent = "  ".repeat(depth);
            let page = item.page.map_or_else(|| "-".to_owned(), |p| format!("p.{}", p + 1));
            out.push_str(&format!("{indent}- {} ({page})\n", item.title));
            walk(out, &item.children, depth + 1, left);
        }
    }
    let mut budget = 120usize;
    walk(out, items, 0, &mut budget);
}

fn append_fields(out: &mut String, fields: &[pdfcraft_engine::FormField]) {
    if fields.is_empty() {
        return;
    }
    out.push_str("\n--- Form Fields ---\n");
    for f in fields.iter().take(60) {
        let kind = match f.kind {
            FormFieldKind::Text => "text",
            FormFieldKind::CheckBox => "checkbox",
            FormFieldKind::Radio => "radio",
            FormFieldKind::PushButton => "button",
            FormFieldKind::Combo => "combo",
            FormFieldKind::List => "list",
            FormFieldKind::Signature => "signature",
        };
        let val = f.value.join(", ");
        out.push_str(&format!("- {} ({kind}): {val}\n", f.name));
    }
}

fn append_comments(out: &mut String, annots: &[pdfcraft_render::Annotation]) {
    if annots.is_empty() {
        return;
    }
    out.push_str("\n--- Existing Comments ---\n");
    for a in annots.iter().take(60) {
        let who = a.author.as_deref().unwrap_or("Unknown");
        let text = a.contents.as_deref().unwrap_or("");
        out.push_str(&format!("- [p.{} idx:{}] {} by {who}: {text}\n", a.page + 1, a.index, a.subtype));
    }
}

fn search_document(app: &PdfCraftApp, input: &Value) -> Result<String, String> {
    let query = input.get("query").and_then(Value::as_str).unwrap_or("").trim();
    if query.is_empty() {
        return Err("`query` is required".to_owned());
    }
    let case_sensitive = input.get("case_sensitive").and_then(Value::as_bool).unwrap_or(false);
    let max_matches = input.get("max_matches").and_then(Value::as_u64).unwrap_or(30).clamp(1, 100) as usize;
    let Some((_, id)) = app.active_ids() else { return Err("no PDF document is open".to_owned()) };
    let Some(doc) = app.session.get(id) else { return Err("active PDF could not be read".to_owned()) };

    let mut matches = Vec::new();
    for page in 0..doc.info.pages.len() {
        if matches.len() >= max_matches {
            break;
        }
        let Some(pt) = page_text_of(doc, page) else { continue };
        for range in pt.find_opts_limited(query, case_sensitive, false, max_matches - matches.len()) {
            let ctx_start = range.start.saturating_sub(24);
            let ctx_end = (range.end + 24).min(pt.glyphs.len());
            let snippet = pt.text_of(ctx_start..ctx_end).replace('\n', " ");
            matches.push(json!({ "page": page + 1, "snippet": snippet }));
            if matches.len() >= max_matches {
                break;
            }
        }
    }
    Ok(Value::Array(matches).to_string())
}

fn check_accessibility(app: &PdfCraftApp) -> Result<String, String> {
    let Some((_, id)) = app.active_ids() else { return Err("no PDF document is open".to_owned()) };
    let Some(doc) = app.session.get(id) else { return Err("active PDF could not be read".to_owned()) };
    let Some(report) = doc.accessibility_check(&a11y::Options::default()) else {
        return Err("this document couldn't be inspected for accessibility".to_owned());
    };
    let mut rules = Vec::new();
    for r in &report.results {
        if matches!(r.status, a11y::Status::Failed | a11y::Status::Manual) {
            let findings: Vec<Value> = r
                .findings
                .iter()
                .take(20)
                .map(|f| {
                    json!({
                        "page": f.page.map(|p| p + 1),
                        "message": f.message,
                        "object": f.object.map(|o| o.num),
                    })
                })
                .collect();
            rules.push(json!({
                "rule": r.rule.name(),
                "status": r.status.label(),
                "findings": findings,
            }));
        }
    }
    let figures: Vec<Value> =
        doc.figures().into_iter().take(40).map(|f| json!({ "figure": f.obj.num, "page": f.page.map(|p| p + 1), "alt": f.alt })).collect();
    Ok(json!({
        "failed": report.count(a11y::Status::Failed),
        "manual": report.count(a11y::Status::Manual),
        "passed": report.count(a11y::Status::Passed),
        "issues": rules,
        "figures": figures,
    })
    .to_string())
}

/// Guards against parameters naming filesystem paths so an external AI can never read or probe local files.
pub(crate) fn reaches_out(params: &Value) -> bool {
    match params {
        Value::Object(map) => map.iter().any(|(k, v)| {
            let k = k.to_ascii_lowercase();
            (v.is_string() && ["path", "file", "folder"].iter().any(|w| k.ends_with(w))) || reaches_out(v)
        }),
        Value::Array(items) => items.iter().any(reaches_out),
        _ => false,
    }
}

/// Applies all changes in a proposal atomically as a single undo step (`Edit::Batch` when multiple).
pub(crate) fn apply_proposal(app: &mut PdfCraftApp, input: &Value) -> Value {
    let summary = input.get("summary").and_then(Value::as_str).unwrap_or("AI Assistant changes").to_owned();
    let mut edits = Vec::new();
    let mut problems = Vec::new();
    let author = if app.comment_prefs.author.trim().is_empty() { "Folio Assistant".to_owned() } else { app.comment_prefs.author.clone() };

    for (c_idx, change) in input["changes"].as_array().into_iter().flatten().enumerate() {
        for step in change["steps"].as_array().into_iter().flatten() {
            let action = step.get("action").or_else(|| step.get("command")).and_then(Value::as_str).unwrap_or_default();
            let params = step.get("params").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
            if reaches_out(&params) {
                problems.push(json!({"change": c_idx, "action": action, "error": "file or folder paths are not permitted"}));
                continue;
            }
            match build_step_edits(app, action, &params, &author) {
                Ok(mut list) => edits.append(&mut list),
                Err(err) => problems.push(json!({"change": c_idx, "action": action, "error": err})),
            }
        }
    }

    if edits.is_empty() {
        return json!({"applied": false, "problems": problems});
    }
    let batch_edit = if edits.len() == 1 { edits.remove(0) } else { Edit::Batch { label: summary, edits } };
    let applied = app.apply_edit(batch_edit);
    if !applied {
        problems.push(json!({"action": "apply", "error": "the document rejected one or more changes"}));
    }
    if problems.is_empty() { json!({"applied": applied}) } else { json!({"applied": applied, "problems": problems}) }
}

fn one_based_page(params: &Value, key: &str, total: usize) -> Result<usize, String> {
    let p = params.get(key).and_then(Value::as_u64).ok_or_else(|| format!("`{key}` (1-based page number) is required"))? as usize;
    if p == 0 || p > total {
        return Err(format!("page {p} is out of range (1..={total})"));
    }
    Ok(p - 1)
}

fn page_list(params: &Value, total: usize) -> Result<Vec<usize>, String> {
    let arr = params.get("pages").and_then(Value::as_array).ok_or("`pages` array is required")?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let p = item.as_u64().ok_or("each item in `pages` must be a 1-based integer")? as usize;
        if p == 0 || p > total {
            return Err(format!("page {p} is out of range (1..={total})"));
        }
        out.push(p - 1);
    }
    if out.is_empty() {
        return Err("`pages` cannot be empty".to_owned());
    }
    Ok(out)
}

fn build_step_edits(app: &PdfCraftApp, action: &str, params: &Value, author: &str) -> Result<Vec<Edit>, String> {
    let Some((_, id)) = app.active_ids() else { return Err("no PDF document is open".to_owned()) };
    let Some(doc) = app.session.get(id) else { return Err("active PDF could not be read".to_owned()) };
    let total = doc.info.pages.len();

    match action {
        "add_note" => build_add_note(doc, params, total, author).map(|e| vec![e]),
        "highlight_text" => build_highlight_text(doc, params, total, author).map(|e| vec![e]),
        "reply_comment" => {
            let page = one_based_page(params, "page", total)?;
            let index = params.get("index").and_then(Value::as_u64).ok_or("`index` (annotation index) is required")? as usize;
            let text = params.get("text").and_then(Value::as_str).ok_or("`text` is required")?.to_owned();
            Ok(vec![Edit::ReplyToAnnotation { page, index, text, author: author.to_owned() }])
        }
        "add_bookmark" => {
            let title = params.get("title").and_then(Value::as_str).ok_or("`title` is required")?.to_owned();
            let page = one_based_page(params, "page", total)?;
            Ok(vec![Edit::AddBookmark { parent: Vec::new(), index: usize::MAX, title, page, left: None, top: None }])
        }
        "set_properties" => build_set_properties(params),
        "fill_field" => build_fill_field(doc, params).map(|e| vec![e]),
        "rotate_pages" => {
            let pages = page_list(params, total)?;
            let degrees = params.get("degrees").and_then(Value::as_i64).ok_or("`degrees` (90, -90, 180, 270) is required")?;
            Ok(vec![Edit::RotatePages { pages, degrees }])
        }
        "delete_pages" => Ok(vec![Edit::DeletePages { pages: page_list(params, total)? }]),
        "insert_blank_page" => build_insert_blank(doc, params, total).map(|e| vec![e]),
        "number_pages" => build_number_pages(params, total).map(|e| vec![e]),
        "set_alt_text" => {
            let figure = params.get("figure").and_then(Value::as_u64).ok_or("`figure` object number is required")? as u32;
            let alt = params.get("alt").and_then(Value::as_str).map(str::to_owned);
            Ok(vec![Edit::SetAltText { figure, alt }])
        }
        "auto_tag_text" => Ok(vec![Edit::AutoTagText]),
        "edit_text_block" => {
            let page = one_based_page(params, "page", total)?;
            let block = params.get("block").and_then(Value::as_u64).ok_or("`block` index is required")? as usize;
            let text = params.get("text").and_then(Value::as_str).ok_or("`text` is required")?.to_owned();
            Ok(vec![Edit::EditTextBlock { page, block, text, style: Default::default() }])
        }
        other => Err(format!("{other} isn't an action the Assistant can run")),
    }
}

fn build_add_note(doc: &pdfcraft_engine::Document, params: &Value, total: usize, author: &str) -> Result<Edit, String> {
    let page = one_based_page(params, "page", total)?;
    let contents = params.get("text").and_then(Value::as_str).ok_or("`text` is required")?.to_owned();
    let info = doc.info.pages.get(page);
    let default_x = info.map_or(540.0, |p| (f64::from(p.width) - 54.0).max(36.0));
    let default_y = info.map_or(720.0, |p| (f64::from(p.height) - 54.0).max(36.0));
    let x = params.get("x").and_then(Value::as_f64).unwrap_or(default_x);
    let y = params.get("y").and_then(Value::as_f64).unwrap_or(default_y);
    let shape = Shape::Note { at: [x, y], icon: NoteIcon::Note };
    let style = Style::default_for(&shape);
    Ok(Edit::AddAnnotation(NewAnnotation { page, shape, style, contents, author: author.to_owned() }))
}

fn build_highlight_text(doc: &pdfcraft_engine::Document, params: &Value, total: usize, author: &str) -> Result<Edit, String> {
    let page = one_based_page(params, "page", total)?;
    let needle = params.get("text").and_then(Value::as_str).ok_or("`text` to mark is required")?;
    let note = params.get("note").and_then(Value::as_str).unwrap_or("").to_owned();
    let kind = match params.get("kind").and_then(Value::as_str).unwrap_or("highlight") {
        "underline" => Markup::Underline,
        "strikeout" => Markup::StrikeOut,
        "squiggly" => Markup::Squiggly,
        _ => Markup::Highlight,
    };
    let pt = page_text_of(doc, page).ok_or_else(|| format!("page {} has no text layer", page + 1))?;
    let ranges = pt.find(needle);
    let first = ranges.first().ok_or_else(|| format!("could not find {needle:?} on page {}", page + 1))?;
    let page_info = doc.info.pages.get(page).ok_or("page info unavailable")?;
    let quads: Vec<[f64; 8]> = pt.line_rects(first.clone()).into_iter().map(|r| page_info.view_rect_to_quad(r)).collect();
    if quads.is_empty() {
        return Err("could not locate bounding quads for matched text".to_owned());
    }
    let shape = Shape::TextMarkup { kind, quads };
    let style = Style::default_for(&shape);
    Ok(Edit::AddAnnotation(NewAnnotation { page, shape, style, contents: note, author: author.to_owned() }))
}

fn build_set_properties(params: &Value) -> Result<Vec<Edit>, String> {
    let mut edits = Vec::new();
    for (param_key, pdf_key) in [("title", "Title"), ("author", "Author"), ("subject", "Subject"), ("keywords", "Keywords")] {
        if let Some(val) = params.get(param_key).and_then(Value::as_str) {
            edits.push(Edit::SetInfo { key: pdf_key.to_owned(), value: val.to_owned() });
        }
    }
    if edits.is_empty() {
        return Err("provide at least one of title, author, subject, or keywords".to_owned());
    }
    Ok(edits)
}

fn build_fill_field(doc: &pdfcraft_engine::Document, params: &Value) -> Result<Edit, String> {
    let name = params.get("name").and_then(Value::as_str).ok_or("`name` is required")?.to_owned();
    let raw = params.get("value").ok_or("`value` is required")?;
    let kind = doc.form.iter().find(|f| f.name == name).map(|f| f.kind);
    let value = match (raw, kind) {
        (Value::Bool(b), _) => FieldValue::Check(*b),
        (Value::Array(arr), _) => FieldValue::Choice(arr.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()),
        (Value::String(s), Some(FormFieldKind::Radio)) => FieldValue::Radio(Some(s.clone())),
        (Value::String(s), Some(FormFieldKind::Combo | FormFieldKind::List)) => FieldValue::Choice(vec![s.clone()]),
        (Value::String(s), _) => FieldValue::Text(s.clone()),
        _ => return Err("`value` must be a string, boolean, or string array".to_owned()),
    };
    Ok(Edit::SetFieldValue { name, value })
}

fn build_insert_blank(doc: &pdfcraft_engine::Document, params: &Value, total: usize) -> Result<Edit, String> {
    let at_1 = params.get("at").and_then(Value::as_u64).unwrap_or((total + 1) as u64).max(1) as usize;
    let at = at_1.saturating_sub(1).min(total);
    let (w, h) = doc.info.pages.first().map_or((612.0, 792.0), |p| (f64::from(p.width), f64::from(p.height)));
    Ok(Edit::InsertBlankPage { at, width: w, height: h })
}

fn build_number_pages(params: &Value, total: usize) -> Result<Edit, String> {
    let from = one_based_page(params, "from", total)?;
    let to = one_based_page(params, "to", total)?.max(from);
    let style = match params.get("style").and_then(Value::as_str).unwrap_or("decimal") {
        "roman_lower" => LabelStyle::LowerRoman,
        "roman_upper" => LabelStyle::UpperRoman,
        "alpha_lower" => LabelStyle::LowerAlpha,
        "alpha_upper" => LabelStyle::UpperAlpha,
        _ => LabelStyle::Decimal,
    };
    let prefix = params.get("prefix").and_then(Value::as_str).unwrap_or("").to_owned();
    let start = params.get("start").and_then(Value::as_u64).unwrap_or(1).max(1) as u32;
    Ok(Edit::NumberPages { from, to, style, prefix, first: start })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_PDF: &[u8] = b"%PDF-1.7
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >> endobj
4 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj
5 0 obj << /Length 58 >> stream
BT /F1 14 Tf 72 700 Td (Quarterly revenue grew twelve percent) Tj ET
endstream endobj
trailer << /Root 1 0 R >>
%%EOF";

    fn open_sample_app() -> PdfCraftApp {
        let mut app = PdfCraftApp::new();
        app.open_bytes("sample.pdf", None, SAMPLE_PDF.to_vec()).expect("sample pdf opens");
        app
    }

    #[test]
    fn read_and_search_tools_extract_pdf_text() {
        let app = open_sample_app();
        let read = run_read_tool(&app, "read_document", &json!({"from_page": 1, "to_page": 1})).unwrap();
        assert!(read.contains("sample.pdf"));
        assert!(read.contains("Quarterly revenue grew twelve percent"));

        let found = run_read_tool(&app, "search_document", &json!({"query": "revenue"})).unwrap();
        let arr: Value = serde_json::from_str(&found).unwrap();
        assert_eq!(arr.as_array().map(Vec::len), Some(1));
        assert_eq!(arr[0]["page"], 1);
    }

    #[test]
    fn applied_proposal_batches_into_single_undo_step() {
        let mut app = open_sample_app();
        let proposal = json!({
            "summary": "Bookmark, highlight, note, and title",
            "changes": [{
                "explanation": "Add title, bookmark, highlight, and note on page 1",
                "steps": [
                    {"action": "set_properties", "params": {"title": "Annual Report"}},
                    {"action": "add_bookmark", "params": {"title": "Summary", "page": 1}},
                    {"action": "highlight_text", "params": {"page": 1, "text": "revenue"}},
                    {"action": "add_note", "params": {"page": 1, "text": "Verify Q4 numbers"}}
                ]
            }]
        });
        let result = apply_proposal(&mut app, &proposal);
        assert_eq!(result, json!({"applied": true}), "{result}");

        let (_, id) = app.active_ids().unwrap();
        let doc = app.session.get(id).unwrap();
        assert_eq!(doc.info.title.as_deref(), Some("Annual Report"));
        assert_eq!(doc.info.outline.len(), 1);
        assert_eq!(doc.info.annotations.len(), 2);

        // One single Undo reverts the entire batch atomically.
        assert!(app.execute("edit.undo"));
        let doc = app.session.get(id).unwrap();
        assert!(doc.info.title.is_none());
        assert!(doc.info.outline.is_empty());
        assert!(doc.info.annotations.is_empty());
    }

    #[test]
    fn paths_and_unknown_actions_are_rejected() {
        let mut app = open_sample_app();
        let proposal = json!({
            "summary": "Blocked actions",
            "changes": [{
                "explanation": "Attempt disallowed steps",
                "steps": [
                    {"action": "add_note", "params": {"page": 1, "text": "x", "file": "/etc/passwd"}},
                    {"action": "run_shell", "params": {"cmd": "ls"}}
                ]
            }]
        });
        let result = apply_proposal(&mut app, &proposal);
        assert_eq!(result["applied"], false);
        assert_eq!(result["problems"].as_array().map(Vec::len), Some(2));
    }
}
