//! AI Assistant side panel (`RightPanel::Assistant`) for Folio.
//!
//! Supports Anthropic Claude and OpenAI-compatible chat-completions providers (ChatGPT, Gemini,
//! Kimi, and local/custom endpoints such as Ollama) on a background worker thread. All PDF edits
//! pass through [`super::assistant_tools`] and wait for explicit Apply/Reject unless auto-apply is on.

#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::channel;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use egui::{CornerRadius, Margin, RichText, Stroke, Ui, pos2, vec2};
use serde_json::{Value, json};

use crate::theme::{self, Tokens};
use crate::{PdfCraftApp, icons, widgets};

use super::assistant_tools;

const DEFAULT_CLAUDE_MODEL: &str = "claude-opus-5-5";
const MAX_STEPS: usize = 30;
const KEY_FILE: &str = "assistant-key";
const LOCAL_ADDRESS: &str = "http://localhost:11434/v1";

struct Preset {
    id: &'static str,
    name: &'static str,
    address: &'static str,
    model: &'static str,
    key_file: &'static str,
    company: &'static str,
    models: &'static [(&'static str, &'static str)],
}

/// The Claude models offered, with list prices in USD per million tokens: input, output, cache
/// read and 5-minute cache write.
const CLAUDE_MODELS: [(&str, &str, [f64; 4]); 4] = [
    ("claude-opus-5-5", "Claude Opus 5.5", [4.0, 20.0, 0.20, 5.0]),
    ("claude-sonnet-5-5", "Claude Sonnet 5.5", [2.0, 10.0, 0.10, 2.5]),
    ("claude-haiku-5-5", "Claude Haiku 5.5", [0.10, 0.50, 0.01, 0.125]),
    ("claude-fable-5-2", "Claude Fable 5.2", [8.0, 40.0, 0.20, 10.0]),
];

const PRESETS: [Preset; 5] = [
    Preset {
        id: "openai",
        name: "ChatGPT",
        address: "https://api.openai.com/v1",
        model: "gpt-5.5",
        key_file: "assistant-key-openai",
        company: "OpenAI",
        models: &[("gpt-5.5", "GPT-5.5"), ("gpt-6.2-sol", "GPT-6.2 Sol"), ("gpt-6.2-astra", "GPT-6.2 Astra")],
    },
    Preset {
        id: "gemini",
        name: "Gemini",
        address: "https://generativelanguage.googleapis.com/v1beta/openai",
        model: "gemini-3-flash-preview",
        key_file: "assistant-key-gemini",
        company: "Google",
        models: &[("gemini-3-flash-preview", "Gemini 3 Flash"), ("gemini-3.5-flash", "Gemini 3.5 Flash")],
    },
    Preset {
        id: "kimi",
        name: "Kimi",
        address: "https://api.moonshot.ai/v1",
        model: "kimi-k3",
        key_file: "assistant-key-kimi",
        company: "Moonshot AI",
        models: &[("kimi-k3", "Kimi K3"), ("kimi-k2.7-code", "Kimi K2.7 Code")],
    },
    Preset { id: "other", name: "Other", address: "", model: "", key_file: "assistant-key-other", company: "", models: &[] },
    // A model on this computer, run by Ollama (see `super::local_models`).
    Preset { id: "local", name: "Local model", address: LOCAL_ADDRESS, model: "", key_file: "assistant-key-local", company: "", models: &[] },
];

fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

fn claude_model(app: &PdfCraftApp) -> &str {
    let m = app.assistant_model.trim();
    if m.starts_with("claude-") { m } else { DEFAULT_CLAUDE_MODEL }
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Service {
    #[default]
    Claude,
    Other {
        provider: &'static str,
        address: String,
        model: String,
    },
}

impl Service {
    fn of(app: &PdfCraftApp) -> Self {
        match preset(&app.assistant_provider) {
            Some(p) => Self::Other {
                provider: p.id,
                address: if p.address.is_empty() { app.assistant_address.trim().trim_end_matches('/').to_owned() } else { p.address.to_owned() },
                model: app.assistant_model.trim().to_owned(),
            },
            None => Self::Claude,
        }
    }

    fn key_file(&self) -> &'static str {
        match self {
            Self::Claude => KEY_FILE,
            Self::Other { provider, .. } => preset(provider).map_or("assistant-key-other", |p| p.key_file),
        }
    }

    fn name(&self) -> String {
        match self {
            Self::Claude => tl!("Claude").to_owned(),
            Self::Other { provider: "other", .. } => tl!("the AI service").to_owned(),
            Self::Other { provider: "local", .. } => tl!("the model on this computer").to_owned(),
            Self::Other { provider, .. } => preset(provider).map_or("", |p| p.name).to_owned(),
        }
    }

    fn custom(&self) -> bool {
        matches!(self, Self::Other { provider: "other", .. })
    }

    /// The Local model choice: a model on this computer, picked from Ollama's own list.
    fn local_model(&self) -> bool {
        matches!(self, Self::Other { provider: "local", .. })
    }

    fn local(&self) -> bool {
        match self {
            Self::Claude => false,
            Self::Other { address, .. } => {
                let host = address.split("://").nth(1).unwrap_or(address).split(['/', ':']).next().unwrap_or("");
                matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1")
            }
        }
    }
}

const SYSTEM: &str = "You are the Assistant inside Folio, a desktop PDF workbench. You help the user inspect, summarize, annotate, organize, fill out, and improve the open PDF.

How to work:
- Call read_document (with page range, e.g. from_page 1, to_page 10) or search_document before commenting on or changing the PDF. Page numbers for read_document, search_document, and propose_changes are 1-based.
- To change the PDF, call propose_changes with a plain-language summary and changes list. Each change has an explanation and ordered steps using these actions: add_note, highlight_text, reply_comment, add_bookmark, set_properties, fill_field, rotate_pages, delete_pages, insert_blank_page, number_pages, set_alt_text, auto_tag_text, edit_text_block.
- Every approved proposal runs atomically as a single undo step. If the user rejects changes, ask what they want instead and do not re-propose the exact same change.
- For accessibility questions, call check_accessibility and inspect figure IDs before proposing set_alt_text or auto_tag_text.
- Keep replies concise, practical, and friendly. Avoid Markdown headings.";

/// What a model on this computer is told as well: it has far less room than a hosted one, and small models tend to
/// answer in the chat instead of changing the PDF.
const LOCAL_NOTE: &str = "You run on the user's own computer with limited room for each reply.

Most important: when the user asks you to add, fill in, mark, fix or change anything, do it IN THE PDF with propose_changes. Never only describe the change in your reply. Your reply only says in one sentence what you proposed.

Each step names its action and puts its details under params, with 1-based page numbers. Example of one change that adds a note to page 1: steps [{\"action\": \"add_note\", \"params\": {\"page\": 1, \"text\": \"Check these figures\"}}].

Call tools through the tool interface; never write a tool call out as text. Keep replies short, read only the pages you need, and work in small parts: propose one part at a time with a few steps, and after it is applied carry straight on with the next part without asking. When the whole request is done, sum up what you did in one or two sentences.";

/// Text in the interface's language, for the local models module.
pub(crate) fn local_tr(s: &'static str) -> String {
    tl!(s).to_owned()
}

#[derive(Clone)]
enum Entry {
    User(String),
    Reply(String),
    Proposal { summary: String, explanations: Vec<String>, state: ProposalState },
    Note(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProposalState {
    Waiting,
    Applied,
    Rejected,
}

struct Approval {
    tool_use_id: String,
    input: Value,
    entry: usize,
    results: Vec<(String, Result<String, String>)>,
}

#[derive(Default)]
struct State {
    messages: Vec<Value>,
    log: Vec<Entry>,
    pending: Option<Receiver<Result<Value, String>>>,
    approval: Option<Approval>,
    draft: String,
    steps: usize,
    key_draft: String,
    service: Service,
    key: Option<String>,
    claude_model: String,
    models: Vec<String>,
    models_of: Option<Service>,
    models_pending: Option<Receiver<Result<Vec<String>, String>>>,
    conversation_usage: Usage,
    session_usage: Usage,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Usage {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
    estimated_usd: f64,
    unpriced_tokens: u64,
    requests: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct TurnUsage {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
    reported_usd: Option<f64>,
}

impl Usage {
    fn record(&mut self, service: &Service, model: &str, turn: TurnUsage) {
        self.input_tokens = self.input_tokens.saturating_add(turn.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(turn.output_tokens);
        self.cache_read_tokens = self.cache_read_tokens.saturating_add(turn.cache_read_tokens);
        self.cache_write_tokens = self.cache_write_tokens.saturating_add(turn.cache_write_tokens);
        self.requests = self.requests.saturating_add(1);
        match estimate_cost(service, model, &turn) {
            Some(usd) => self.estimated_usd += usd,
            None => {
                self.unpriced_tokens =
                    self.unpriced_tokens.saturating_add(turn.input_tokens.saturating_add(turn.output_tokens).saturating_add(turn.cache_read_tokens));
            }
        }
    }

    fn total_input(self) -> u64 {
        self.input_tokens.saturating_add(self.cache_read_tokens).saturating_add(self.cache_write_tokens)
    }
}

fn read_turn_usage(service: &Service, response: &Value) -> Option<TurnUsage> {
    let usage = response.get("usage").filter(|u| u.is_object())?;
    let u = |k: &str| usage.get(k).and_then(Value::as_u64).unwrap_or(0);
    let reported_usd = usage.get("cost").or_else(|| usage.get("total_cost")).and_then(Value::as_f64).filter(|c| c.is_finite() && *c >= 0.0);
    match service {
        Service::Claude => Some(TurnUsage {
            input_tokens: u("input_tokens"),
            output_tokens: u("output_tokens"),
            cache_read_tokens: u("cache_read_input_tokens"),
            cache_write_tokens: u("cache_creation_input_tokens"),
            reported_usd,
        }),
        Service::Other { .. } => {
            let input_tokens = usage.get("prompt_tokens").or_else(|| usage.get("input_tokens")).and_then(Value::as_u64).unwrap_or(0);
            let output_tokens = usage.get("completion_tokens").or_else(|| usage.get("output_tokens")).and_then(Value::as_u64).unwrap_or(0);
            let cache_read_tokens = usage
                .get("prompt_tokens_details")
                .and_then(|d| d.get("cached_tokens"))
                .or_else(|| usage.get("cached_tokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            Some(TurnUsage { input_tokens, output_tokens, cache_read_tokens, cache_write_tokens: 0, reported_usd })
        }
    }
}

/// The cost of one reply in USD: what the service reported, nothing for a model on this
/// computer, or Claude's list prices. Other services' prices are not known here (`None`).
fn estimate_cost(service: &Service, model: &str, u: &TurnUsage) -> Option<f64> {
    if let Some(reported) = u.reported_usd {
        return Some(reported);
    }
    if service.local() {
        return Some(0.0);
    }
    let Service::Claude = service else { return None };
    let model = if model.is_empty() { DEFAULT_CLAUDE_MODEL } else { model };
    let [input, output, read, write] = CLAUDE_MODELS.iter().find(|(id, ..)| *id == model).map(|(.., p)| *p)?;
    Some(
        (u.input_tokens as f64 * input + u.output_tokens as f64 * output + u.cache_read_tokens as f64 * read + u.cache_write_tokens as f64 * write)
            / 1_000_000.0,
    )
}

fn format_usd(usd: f64) -> String {
    if usd < 0.000_05 {
        "$0.00".to_owned()
    } else if usd < 0.01 {
        format!("${usd:.4}")
    } else {
        format!("${usd:.2}")
    }
}

fn format_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn shared(ctx: &egui::Context) -> Arc<Mutex<State>> {
    ctx.data_mut(|d| d.get_temp_mut_or_insert_with(egui::Id::unique("sedge.assistant"), || Arc::new(Mutex::new(State::default()))).clone())
}

fn key(app: &PdfCraftApp, service: &Service) -> Option<String> {
    if cfg!(test) {
        return None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if *service == Service::Claude
            && let Some(k) = std::env::var("ANTHROPIC_API_KEY").ok().filter(|k| !k.trim().is_empty())
        {
            return Some(k.trim().to_owned());
        }
        let path = app.settings_dir.as_ref()?.join(service.key_file());
        std::fs::read_to_string(path).ok().map(|k| k.trim().to_owned()).filter(|k| !k.is_empty())
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (app, service);
        None
    }
}

fn save_key(app: &PdfCraftApp, service: &Service, secret: &str) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir = app.settings_dir.as_ref().ok_or_else(|| tl!("There is no settings folder to keep the key in.").to_owned())?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let path = dir.join(service.key_file());
        #[cfg(unix)]
        {
            use std::io::Write as _;
            use std::os::unix::fs::OpenOptionsExt as _;
            let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&path).map_err(|e| e.to_string())?;
            f.write_all(secret.trim().as_bytes()).map_err(|e| e.to_string())
        }
        #[cfg(not(unix))]
        {
            std::fs::write(&path, secret.trim()).map_err(|e| e.to_string())
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (app, service, secret);
        Err(tl!("The Assistant is only available in the desktop app.").to_owned())
    }
}

fn forget_key(app: &PdfCraftApp, service: &Service) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = &app.settings_dir {
        let _ = std::fs::remove_file(dir.join(service.key_file()));
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (app, service);
}

pub(crate) fn ready(app: &PdfCraftApp) -> bool {
    match Service::of(app) {
        Service::Claude => key(app, &Service::Claude).is_some(),
        Service::Other { address, model, .. } => !address.is_empty() && !model.is_empty() && !cfg!(test),
    }
}

fn send(st: &mut State) {
    st.steps += 1;
    let service = st.service.clone();
    let api_key = st.key.clone();
    let body = request_body(st);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (tx, rx) = channel();
        st.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(request(&service, api_key.as_deref(), &body));
        });
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (service, api_key, body);
        st.log.push(Entry::Note(tl!("The Assistant is only available in the desktop app.").to_owned()));
    }
}

/// The request for the conversation so far, in the service's own form.
fn request_body(st: &State) -> Value {
    let tools = assistant_tools::tools_schema();
    match &st.service {
        Service::Claude => {
            let model = if st.claude_model.is_empty() { DEFAULT_CLAUDE_MODEL } else { st.claude_model.as_str() };
            let mut body = json!({
                "model": model,
                "max_tokens": 16000,
                "thinking": {"type": "adaptive"},
                "output_config": {"effort": "medium"},
                "cache_control": {"type": "ephemeral"},
                "system": SYSTEM,
                "tools": tools,
                "messages": st.messages,
            });
            // A refused request moves to a model the service picks (not offered for Haiku).
            if !model.contains("haiku") {
                body["fallbacks"] = json!("default");
            }
            body
        }
        Service::Other { model, .. } => {
            let functions: Vec<Value> = tools
                .as_array()
                .into_iter()
                .flatten()
                .map(|t| json!({"type": "function", "function": {"name": t["name"], "description": t["description"], "parameters": t["input_schema"]}}))
                .collect();
            let system = if st.service.local_model() { format!("{SYSTEM}\n\n{LOCAL_NOTE}") } else { SYSTEM.to_owned() };
            let mut messages = vec![json!({"role": "system", "content": system})];
            messages.extend(st.messages.iter().cloned());
            json!({"model": model, "messages": messages, "tools": functions})
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn request(service: &Service, api_key: Option<&str>, body: &Value) -> Result<Value, String> {
    // A model on this computer goes through Ollama's own chat, which takes the room to use.
    if service.local_model() {
        return super::local_models::chat(body);
    }
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(!service.local())
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(600)))
        .http_status_as_error(false)
        .user_agent("Folio")
        .build()
        .new_agent();
    let name = service.name();
    let sent = match service {
        Service::Claude => {
            let mut req = agent
                .post("https://api.anthropic.com/v1/messages")
                .header("x-api-key", api_key.unwrap_or_default())
                .header("anthropic-version", "2026-10-21")
                .header("content-type", "application/json");
            if body.get("fallbacks").is_some() {
                req = req.header("anthropic-beta", "server-side-fallback-2026-07-01");
            }
            req.send(body.to_string())
        }
        Service::Other { address, .. } => {
            let mut req = agent.post(format!("{address}/chat/completions")).header("content-type", "application/json");
            if let Some(k) = api_key {
                req = req.header("authorization", format!("Bearer {k}"));
            }
            req.send(body.to_string())
        }
    };
    let mut response = sent.map_err(|e| crate::i18n::fmt(tl!("Couldn't reach {name}: {error}"), &[("name", &name), ("error", &e.to_string())]))?;
    let status = response.status().as_u16();
    let text = response.body_mut().with_config().limit(32 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())?;
    let value: Value = serde_json::from_str(&text).map_err(|_| {
        crate::i18n::fmt(tl!("{name} sent an answer Folio couldn't read (status {status})."), &[("name", &name), ("status", &status.to_string())])
    })?;
    match status {
        200 => Ok(value),
        401 | 403 => Err(tl!("The API key wasn't accepted. Check it, or remove it below and paste a new one.").to_owned()),
        404 => Err(tl!("The service didn't recognize the address or the model. Check both below.").to_owned()),
        429 => Err(tl!("Too many requests right now. Wait a moment and try again.").to_owned()),
        500..=599 => Err(crate::i18n::fmt(tl!("{name} is busy or unavailable. Try again in a moment."), &[("name", &name)])),
        _ => Err(value["error"]["message"].as_str().map_or_else(|| format!("{} {status}", tl!("The request failed:")), str::to_owned)),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Stop {
    Done,
    Tools,
    Refusal,
    TooLong,
    Pause,
}

struct Turn {
    message: Value,
    texts: Vec<String>,
    calls: Vec<(String, String, Result<Value, String>)>,
    stop: Stop,
    usage: Option<TurnUsage>,
}

fn read_turn(service: &Service, response: &Value) -> Turn {
    let usage = read_turn_usage(service, response);
    match service {
        Service::Claude => {
            let content = response["content"].clone();
            let blocks = content.as_array().cloned().unwrap_or_default();
            let texts = blocks.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str().map(str::to_owned)).collect();
            let calls = blocks
                .iter()
                .filter(|b| b["type"] == "tool_use")
                .map(|b| (b["id"].as_str().unwrap_or_default().to_owned(), b["name"].as_str().unwrap_or_default().to_owned(), Ok(b["input"].clone())))
                .collect();
            let stop = match response["stop_reason"].as_str() {
                Some("refusal") => Stop::Refusal,
                Some("max_tokens") => Stop::TooLong,
                Some("pause_turn") => Stop::Pause,
                Some("tool_use") => Stop::Tools,
                _ => Stop::Done,
            };
            Turn { message: json!({"role": "assistant", "content": content}), texts, calls, stop, usage }
        }
        Service::Other { .. } => {
            let choice = &response["choices"][0];
            let mut message = choice["message"].clone();
            if !message.is_object() {
                message = json!({"role": "assistant", "content": ""});
            }
            message["role"] = json!("assistant");
            let texts = message["content"].as_str().map(str::to_owned).into_iter().collect();
            let calls: Vec<_> = message["tool_calls"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| {
                    let id = c["id"].as_str().unwrap_or_default().to_owned();
                    let name = c["function"]["name"].as_str().unwrap_or_default().to_owned();
                    let input = match &c["function"]["arguments"] {
                        Value::String(t) => serde_json::from_str(t).map_err(|e| format!("the arguments weren't valid JSON: {e}")),
                        other => Ok(other.clone()),
                    };
                    (id, name, input)
                })
                .collect();
            let stop = match choice["finish_reason"].as_str() {
                _ if !calls.is_empty() => Stop::Tools,
                Some("length") => Stop::TooLong,
                Some("content_filter") => Stop::Refusal,
                _ => Stop::Done,
            };
            Turn { message, texts, calls, stop, usage }
        }
    }
}

pub(crate) fn ask(app: &PdfCraftApp, ctx: &egui::Context, text: String) {
    if !ready(app) {
        return;
    }
    let service = Service::of(app);
    let shared = shared(ctx);
    let Ok(mut st) = shared.lock() else { return };
    if st.pending.is_some() || st.approval.is_some() {
        return;
    }
    if st.service != service {
        st.messages.clear();
        st.conversation_usage = Usage::default();
        st.service = service.clone();
    }
    st.key = key(app, &service);
    st.claude_model = claude_model(app).to_owned();
    st.log.push(Entry::User(text.clone()));
    st.messages.push(json!({"role": "user", "content": text}));
    st.steps = 0;
    send(&mut st);
    ctx.request_repaint();
}

/// Polls finished HTTP responses and runs non-destructive tools cleanly between frames.
pub(crate) fn tick(app: &mut PdfCraftApp, ctx: &egui::Context) {
    let shared = shared(ctx);
    let Ok(mut st) = shared.lock() else { return };
    let Some(rx) = st.pending.as_ref() else { return };
    let answer = match rx.try_recv() {
        Ok(a) => a,
        Err(TryRecvError::Empty) => {
            ctx.request_repaint_after(Duration::from_millis(150));
            return;
        }
        Err(TryRecvError::Disconnected) => Err(tl!("The request stopped unexpectedly.").to_owned()),
    };
    st.pending = None;
    let response = match answer {
        Ok(r) => r,
        Err(e) => {
            st.log.push(Entry::Note(e));
            if st.messages.last().is_some_and(|m| m["role"] == "user" && m["content"].is_string()) {
                st.messages.pop();
            }
            return;
        }
    };
    let turn = read_turn(&st.service, &response);
    if let Some(usage) = turn.usage {
        let model = match &st.service {
            Service::Claude => st.claude_model.clone(),
            Service::Other { model, .. } => model.clone(),
        };
        let service = st.service.clone();
        st.conversation_usage.record(&service, &model, usage);
        st.session_usage.record(&service, &model, usage);
    }
    st.messages.push(turn.message);
    for reply in turn.texts.iter().filter(|t| !t.trim().is_empty()) {
        st.log.push(Entry::Reply(reply.trim().to_owned()));
    }
    match turn.stop {
        Stop::Refusal => st.log.push(Entry::Note(tl!("The model declined this request.").to_owned())),
        Stop::TooLong => {
            let note = if st.service.local_model() {
                tl!("The answer was too long for this model and was cut off. Ask for less at a time, or choose a bigger model.")
            } else {
                tl!("The answer was too long and was cut off.")
            };
            st.log.push(Entry::Note(note.to_owned()));
        }
        Stop::Pause => send(&mut st),
        Stop::Done => {}
        Stop::Tools => dispatch_turn_tools(app, &mut st, turn.calls),
    }
}

fn dispatch_turn_tools(app: &mut PdfCraftApp, st: &mut State, calls: Vec<(String, String, Result<Value, String>)>) {
    let mut results = Vec::new();
    let mut held = None;
    for (id, name, input) in calls {
        let input = match input {
            Ok(v) => v,
            Err(e) => {
                results.push((id, Err(e)));
                continue;
            }
        };
        if name == "propose_changes" {
            match handle_proposal_call(app, st, &id, &input, held.is_some()) {
                Ok(Some(hold)) => {
                    held = Some(hold);
                    continue;
                }
                Ok(None) => {
                    let applied = assistant_tools::apply_proposal(app, &input);
                    results.push((id, Ok(applied.to_string())));
                }
                Err(err) => results.push((id, Err(err))),
            }
        } else {
            results.push((id, assistant_tools::run_read_tool(app, &name, &input)));
        }
    }
    if let Some((tool_use_id, input, entry)) = held {
        st.approval = Some(Approval { tool_use_id, input, entry, results });
    } else {
        answer_tools(st, results);
    }
}

fn handle_proposal_call(
    app: &PdfCraftApp,
    st: &mut State,
    id: &str,
    input: &Value,
    already_holding: bool,
) -> Result<Option<(String, Value, usize)>, String> {
    let valid = input["summary"].is_string()
        && input["changes"].as_array().is_some_and(|c| c.iter().all(|c| c["explanation"].is_string() && c["steps"].is_array()));
    if !valid {
        return Err("`summary` and `changes` (each with `explanation` and `steps`) are required".to_owned());
    }
    if !app.assistant_auto && already_holding {
        return Err("Propose one set of changes at a time; wait for the user to approve or reject the previous proposal first.".to_owned());
    }
    let explanations = input["changes"].as_array().into_iter().flatten().filter_map(|c| c["explanation"].as_str().map(str::to_owned)).collect();
    let initial_state = if app.assistant_auto { ProposalState::Applied } else { ProposalState::Waiting };
    st.log.push(Entry::Proposal { summary: input["summary"].as_str().unwrap_or_default().to_owned(), explanations, state: initial_state });
    let entry = st.log.len() - 1;
    if app.assistant_auto { Ok(None) } else { Ok(Some((id.to_owned(), input.clone(), entry))) }
}

fn answer_tools(st: &mut State, results: Vec<(String, Result<String, String>)>) {
    match st.service {
        Service::Claude => {
            let blocks: Vec<Value> = results
                .into_iter()
                .map(|(id, r)| match r {
                    Ok(text) => json!({"type": "tool_result", "tool_use_id": id, "content": text}),
                    Err(e) => json!({"type": "tool_result", "tool_use_id": id, "content": e, "is_error": true}),
                })
                .collect();
            st.messages.push(json!({"role": "user", "content": blocks}));
        }
        Service::Other { .. } => {
            for (id, r) in results {
                let content = r.unwrap_or_else(|e| format!("Error: {e}"));
                st.messages.push(json!({"role": "tool", "tool_call_id": id, "content": content}));
            }
        }
    }
    if st.steps >= MAX_STEPS {
        st.log.push(Entry::Note(tl!("The Assistant stopped after many steps. Ask again to carry on.").to_owned()));
        return;
    }
    send(st);
}

fn decide(app: &mut PdfCraftApp, st: &mut State, apply_them: bool) {
    let Some(a) = st.approval.take() else { return };
    let text = if apply_them {
        assistant_tools::apply_proposal(app, &a.input).to_string()
    } else {
        "The user rejected these changes; nothing was changed.".to_owned()
    };
    if let Some(Entry::Proposal { state, .. }) = st.log.get_mut(a.entry) {
        *state = if apply_them { ProposalState::Applied } else { ProposalState::Rejected };
    }
    let mut results = a.results;
    results.push((a.tool_use_id, Ok(text)));
    answer_tools(st, results);
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch_models(service: &Service, api_key: Option<&str>) -> Result<Vec<String>, String> {
    let Service::Other { address, .. } = service else { return Ok(vec![DEFAULT_CLAUDE_MODEL.to_owned()]) };
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(!service.local())
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent("Folio")
        .build()
        .new_agent();
    let mut req = agent.get(format!("{address}/models"));
    if let Some(k) = api_key {
        req = req.header("authorization", format!("Bearer {k}"));
    }
    let mut response =
        req.call().map_err(|e| crate::i18n::fmt(tl!("Couldn't reach {name}: {error}"), &[("name", &service.name()), ("error", &e.to_string())]))?;
    let status = response.status().as_u16();
    let text = response.body_mut().with_config().limit(8 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())?;
    match status {
        200 => {}
        401 | 403 => return Err(tl!("The API key wasn't accepted. Check it, or remove it and paste a new one.").to_owned()),
        _ => return Err(crate::i18n::fmt(tl!("The service didn't list its models (status {status})."), &[("status", &status.to_string())])),
    }
    let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let mut ids: Vec<String> = value["data"]
        .as_array()
        .or_else(|| value["models"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str().or_else(|| m["name"].as_str()))
        .map(|id| id.trim_start_matches("models/").to_owned())
        .collect();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// Draws the entire Assistant right panel, including header, scrollable conversation/settings, and pinned spend footer.
/// Returns `true` when the panel's Close button is clicked.
pub(crate) fn panel_frame(app: &mut PdfCraftApp, ui: &mut Ui) -> bool {
    let t = Tokens::get(ui.ctx());
    let mut close = false;
    egui::Frame::NONE.fill(t.panel).inner_margin(Margin { left: 14, right: 12, top: 12, bottom: 8 }).stroke(Stroke::new(1.0, t.divider)).show(
        ui,
        |ui| {
            close = draw_header(app, ui, &t);
            ui.add_space(6.0);
            let spend_reserve = 50.0;
            let body_h = (ui.available_height() - spend_reserve).max(140.0);
            egui::ScrollArea::vertical()
                .id_salt("sedge.assistant.scroll")
                .max_height(body_h)
                .min_scrolled_height(body_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width((ui.available_width() - 6.0).max(200.0));
                    panel_body(app, ui, &t);
                });
            ui.add_space(4.0);
            spending_bar(app, ui, &t);
        },
    );
    super::local_models::show(ui.ctx(), local_ink(&t), &mut app.assistant_model);
    close
}

/// The theme's colours for the local models list and window.
fn local_ink(t: &Tokens) -> super::local_models::Ink {
    super::local_models::Ink { text: t.text, muted: t.text_muted, accent: t.accent, on_accent: t.accent_text, soft: t.accent_soft, hover: t.hover }
}

fn draw_header(app: &PdfCraftApp, ui: &mut Ui, t: &Tokens) -> bool {
    let mut close = false;
    let service = Service::of(app);
    let byline = service_byline(app, &service);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.horizontal(|ui| {
                ui.add(icons::image("sparkles", 16.0, t.accent));
                ui.label(RichText::new(tl!("Assistant")).font(theme::semibold(15.5)).color(t.text));
            });
            if service.local_model() && !app.assistant_model.trim().is_empty() {
                let name = super::local_models::display_name(&app.assistant_model);
                let line = crate::i18n::fmt(tl!("Using {model} on this computer"), &[("model", &name)]);
                super::local_models::marked_label(ui, local_ink(t), &line, 11.5, t.text_muted);
            } else {
                ui.label(RichText::new(byline).font(theme::regular(11.5)).color(t.text_muted));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::button(ui, "x", 26.0, false, tl!("Close")).clicked() {
                close = true;
            }
        });
    });
    close
}

fn service_byline(app: &PdfCraftApp, service: &Service) -> String {
    match service {
        Service::Claude => {
            let id = claude_model(app);
            let label = CLAUDE_MODELS.iter().find(|(i, ..)| *i == id).map_or(id, |(_, n, _)| *n);
            crate::i18n::fmt(tl!("Using {model}"), &[("model", label)])
        }
        Service::Other { model, provider, .. } if !model.is_empty() => {
            let label = preset(provider).and_then(|p| p.models.iter().find(|(i, _)| i == model)).map_or(model.as_str(), |(_, n)| *n);
            crate::i18n::fmt(tl!("Using {model}"), &[("model", label)])
        }
        s if s.custom() => tl!("Another AI service").to_owned(),
        s => crate::i18n::fmt(tl!("Works with {name}"), &[("name", &s.name())]),
    }
}

fn panel_body(app: &mut PdfCraftApp, ui: &mut Ui, t: &Tokens) {
    let service = Service::of(app);
    let shared = shared(ui.ctx());
    let Ok(mut st) = shared.lock() else { return };
    let open_key = egui::Id::unique("sedge.assistant.settings");
    let mut show_settings = ui.data(|d| d.get_temp::<bool>(open_key)).unwrap_or(false);

    if !ready(app) {
        ui.add(
            egui::Label::new(
                RichText::new(tl!("Ask for summaries, annotations, accessibility checks, or page edits with your own AI key or local model."))
                    .font(theme::regular(12.0))
                    .color(t.text_muted),
            )
            .wrap(),
        );
        ui.add_space(8.0);
        settings(app, ui, t, &mut st);
        return;
    }

    ui.add(widgets::checkbox(&mut app.assistant_auto, tl!("Apply changes without asking")));
    ui.add_space(4.0);
    if st.log.is_empty() {
        ui.add(
            egui::Label::new(
                RichText::new(tl!(
                    "Try: \"Summarize this PDF\", \"Add bookmarks for the main sections\", or \"Check this document for accessibility issues\"."
                ))
                .font(theme::regular(12.0))
                .color(t.text_muted),
            )
            .wrap(),
        );
    }

    if let Some((_, yes)) = draw_log(ui, t, &st.log) {
        decide(app, &mut st, yes);
    }

    let busy = st.pending.is_some();
    if busy {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0).color(t.accent));
            ui.add_space(6.0);
            ui.label(RichText::new(tl!("Working…")).font(theme::regular(12.0)).color(t.text_muted));
        });
    }

    ui.add_space(10.0);
    let ctx = ui.ctx().clone();
    if let Some(question) = draw_composer(ui, t, &mut st, busy) {
        drop(st);
        ask(app, &ctx, question);
    } else {
        drop(st);
    }

    ui.add_space(12.0);
    let chevron = if show_settings { "chevron-down" } else { "chevron-right" };
    let toggle_resp = ui.horizontal(|ui| {
        let icon_r = icons::button(ui, chevron, 20.0, false, tl!("AI service and key"));
        let text_r = ui.add(egui::Button::new(RichText::new(tl!("AI service and key")).font(theme::medium(12.5)).color(t.text)).frame(false));
        icon_r.clicked() || text_r.clicked()
    });
    if toggle_resp.inner {
        show_settings = !show_settings;
        ui.data_mut(|d| d.insert_temp(open_key, show_settings));
    }
    if show_settings {
        let state = self::shared(ui.ctx());
        if let Ok(mut st) = state.lock() {
            settings(app, ui, t, &mut st);
        }
    } else {
        privacy(ui, t, &service);
    }
}

fn draw_log(ui: &mut Ui, t: &Tokens, log: &[Entry]) -> Option<(usize, bool)> {
    let mut decision = None;
    for (i, entry) in log.iter().enumerate() {
        ui.add_space(6.0);
        match entry {
            Entry::User(text) => {
                egui::Frame::new().fill(t.accent_soft).corner_radius(CornerRadius::same(t.radius)).inner_margin(Margin::symmetric(10, 6)).show(
                    ui,
                    |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(text).font(theme::regular(12.5)).color(t.text)).wrap());
                    },
                );
            }
            Entry::Reply(text) => {
                ui.add(egui::Label::new(RichText::new(text).font(theme::regular(12.5)).color(t.text)).wrap());
            }
            Entry::Note(text) => {
                ui.add(egui::Label::new(RichText::new(text).font(theme::regular(12.0)).color(t.text_muted).italics()).wrap());
            }
            Entry::Proposal { summary, explanations, state } => {
                let border = if *state == ProposalState::Waiting { t.accent } else { t.border };
                egui::Frame::new()
                    .fill(t.field)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(CornerRadius::same(t.radius))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(tl!("Proposed changes")).font(theme::regular(11.0)).color(t.text_muted));
                        ui.add(egui::Label::new(RichText::new(summary).font(theme::semibold(12.5)).color(t.text)).wrap());
                        for (n, e) in explanations.iter().enumerate() {
                            ui.add(egui::Label::new(RichText::new(format!("{}. {e}", n + 1)).font(theme::regular(12.0)).color(t.text)).wrap());
                        }
                        ui.add_space(6.0);
                        match state {
                            ProposalState::Waiting => {
                                ui.horizontal(|ui| {
                                    if widgets::pill_button(ui, tl!("Apply"), true).clicked() {
                                        decision = Some((i, true));
                                    }
                                    ui.add_space(8.0);
                                    if widgets::pill_button(ui, tl!("Reject"), false).clicked() {
                                        decision = Some((i, false));
                                    }
                                });
                            }
                            ProposalState::Applied => {
                                ui.label(
                                    RichText::new(tl!("Applied. Undo takes them back in one step.")).font(theme::regular(11.5)).color(t.accent_text),
                                );
                            }
                            ProposalState::Rejected => {
                                ui.label(RichText::new(tl!("Rejected.")).font(theme::regular(11.5)).color(t.text_muted));
                            }
                        }
                    });
            }
        }
    }
    decision
}

fn draw_composer(ui: &mut Ui, t: &Tokens, st: &mut State, busy: bool) -> Option<String> {
    let waiting = st.approval.is_some();
    let can_type = !busy && !waiting;
    ui.add_enabled_ui(can_type, |ui| {
        egui::Frame::new()
            .fill(t.field)
            .stroke(Stroke::new(1.0, t.border))
            .corner_radius(CornerRadius::same(t.radius))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                // Grows with the text to about 12 lines, then scrolls.
                egui::ScrollArea::vertical().id_salt("sedge.assistant.promptScroll").max_height(230.0).show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut st.draft)
                            .id(egui::Id::unique("sedge.assistant.prompt"))
                            .hint_text(tl!("Ask the Assistant…"))
                            .desired_rows(3)
                            .desired_width(ui.available_width())
                            .frame(egui::Frame::NONE),
                    )
                    .accessible_name(tl!("Ask the Assistant"));
                });
            });
    });
    ui.add_space(6.0);
    let mut ask_text = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        let can_send = can_type && !st.draft.trim().is_empty();
        if ui.add_enabled_ui(can_send, |ui| widgets::pill_button(ui, tl!("Send"), true)).inner.clicked() {
            ask_text = Some(st.draft.trim().to_owned());
            st.draft.clear();
        }
        if busy && widgets::pill_button(ui, tl!("Stop"), false).clicked() {
            st.pending = None;
            st.log.push(Entry::Note(tl!("Stopped.").to_owned()));
        }
        if !busy && !st.log.is_empty() && widgets::pill_button(ui, tl!("New conversation"), false).clicked() {
            let session_usage = st.session_usage;
            *st = State { session_usage, ..State::default() };
        }
    });
    ask_text
}

fn settings(app: &mut PdfCraftApp, ui: &mut Ui, t: &Tokens, st: &mut State) {
    let names: Vec<(&str, String)> = std::iter::once(("claude", "Claude".to_owned()))
        .chain(PRESETS.iter().map(|p| {
            let name = match p.id {
                "other" => tl!("Other").to_owned(),
                "local" => tl!("Local model").to_owned(),
                _ => p.name.to_owned(),
            };
            (p.id, name)
        }))
        .collect();
    let current = if preset(&app.assistant_provider).is_some() { app.assistant_provider.as_str() } else { "claude" };
    let shown = names.iter().find(|(id, _)| *id == current).map(|(_, n)| n.clone()).unwrap_or_default();

    let svc_label = ui.label(RichText::new(tl!("AI service")).font(theme::regular(12.0)).color(t.text_muted));
    let mut picked_id: Option<&'static str> = None;
    craft_ui::ComboBox::from_id_salt("sedge.assistant.service")
        .selected_text(shown)
        .width(200.0)
        .show_ui(ui, |ui| {
            for (id, label) in &names {
                if ui.selectable_label(*id == current, label).clicked() {
                    picked_id = Some(*id);
                    ui.close();
                }
            }
        })
        .response
        .labelled_by(svc_label.id);
    if let Some(id) = picked_id
        && id != current
    {
        app.assistant_model = preset(id).map_or_else(|| DEFAULT_CLAUDE_MODEL.to_owned(), |p| p.model.to_owned());
        app.assistant_provider = id.to_owned();
    }

    let service = Service::of(app);
    ui.add_space(6.0);
    if service.local_model() {
        // No address, key or price: the models on this computer, and a way to download more.
        super::local_models::picker(ui, local_ink(t), &mut app.assistant_model);
        ui.add_space(8.0);
        privacy(ui, t, &service);
        return;
    }
    if service.custom() {
        ui.add(
            egui::Label::new(
                RichText::new(tl!("Any service or local server (such as Ollama) with a chat-completions API."))
                    .font(theme::regular(11.5))
                    .color(t.text_muted),
            )
            .wrap(),
        );
        let addr_label = ui.label(RichText::new(tl!("Address")).font(theme::regular(12.0)).color(t.text_muted));
        ui.add(widgets::line(&mut app.assistant_address).desired_width(ui.available_width()).hint_text("https://…/v1")).labelled_by(addr_label.id);
        if ui.button(tl!("Use a model on this computer")).clicked() {
            app.assistant_address = LOCAL_ADDRESS.to_owned();
        }
        ui.add_space(4.0);
    }

    model_picker(app, ui, t, st, &service);
    fetch_models_controls(app, ui, t, st, &service);
    api_key_controls(app, ui, t, st, &service);

    ui.add_space(8.0);
    privacy(ui, t, &service);
}

fn model_picker(app: &mut PdfCraftApp, ui: &mut Ui, t: &Tokens, st: &State, service: &Service) {
    let mut known: Vec<(String, String)> = match service {
        Service::Claude => CLAUDE_MODELS.iter().map(|(i, n, _)| ((*i).to_owned(), (*n).to_owned())).collect(),
        Service::Other { provider, .. } => {
            preset(provider).map(|p| p.models.iter().map(|(i, n)| ((*i).to_owned(), (*n).to_owned())).collect()).unwrap_or_default()
        }
    };
    if st.models_of.as_ref().is_some_and(|s| s.key_file() == service.key_file()) {
        for m in &st.models {
            if !known.iter().any(|(i, _)| i == m) {
                known.push((m.clone(), m.clone()));
            }
        }
    }
    let other = tl!("Another model…").to_owned();
    let typed_key = egui::Id::unique("sedge.assistant.typedModel");
    let current = if *service == Service::Claude { claude_model(app).to_owned() } else { app.assistant_model.trim().to_owned() };
    let mut typing =
        ui.data(|d| d.get_temp::<bool>(typed_key)).unwrap_or(false) || (!current.is_empty() && !known.iter().any(|(i, _)| *i == current));
    let shown = if typing { other.clone() } else { known.iter().find(|(i, _)| *i == current).map(|(_, n)| n.clone()).unwrap_or_default() };

    let model_label = ui.label(RichText::new(tl!("Model")).font(theme::regular(12.0)).color(t.text_muted));
    let mut picked: Option<String> = None;
    craft_ui::ComboBox::from_id_salt("sedge.assistant.model")
        .selected_text(shown.clone())
        .width(ui.available_width().min(220.0))
        .show_ui(ui, |ui| {
            for (id, name) in &known {
                if ui.selectable_label(*id == current && !typing, name).clicked() {
                    picked = Some(id.clone());
                    ui.close();
                }
            }
            if ui.selectable_label(typing, &other).clicked() {
                picked = Some(other.clone());
                ui.close();
            }
        })
        .response
        .labelled_by(model_label.id);

    if let Some(choice) = picked {
        typing = choice == other;
        if !typing {
            app.assistant_model = choice;
        }
        ui.data_mut(|d| d.insert_temp(typed_key, typing));
    }
    if typing {
        let name_label = ui.label(RichText::new(tl!("Model name")).font(theme::regular(12.0)).color(t.text_muted));
        ui.add(widgets::line(&mut app.assistant_model).desired_width(ui.available_width()).hint_text(tl!("Model name"))).labelled_by(name_label.id);
    }
}

fn fetch_models_controls(app: &PdfCraftApp, ui: &mut Ui, t: &Tokens, st: &mut State, service: &Service) {
    let Service::Other { address, .. } = service else { return };
    if let Some(rx) = &st.models_pending
        && let Ok(result) = rx.try_recv()
    {
        st.models_pending = None;
        match result {
            Ok(list) if list.is_empty() => st.log.push(Entry::Note(tl!("The service didn't list any models.").to_owned())),
            Ok(list) => {
                st.models = list;
                st.models_of = Some(service.clone());
            }
            Err(e) => st.log.push(Entry::Note(e)),
        }
    }
    let has_key = key(app, service).is_some();
    if st.models_pending.is_some() {
        ui.ctx().request_repaint_after(Duration::from_millis(200));
        ui.label(RichText::new(tl!("Asking the service for its models…")).font(theme::regular(11.5)).color(t.text_muted));
    } else if !st.models_of.as_ref().is_some_and(|s| s.key_file() == service.key_file())
        && (has_key || service.local())
        && !address.is_empty()
        && ui.button(tl!("Choose from the service's models")).clicked()
    {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (tx, rx) = channel();
            st.models_pending = Some(rx);
            let (svc, k) = (service.clone(), key(app, service));
            std::thread::spawn(move || {
                let _ = tx.send(fetch_models(&svc, k.as_deref()));
            });
        }
    }
}

fn api_key_controls(app: &PdfCraftApp, ui: &mut Ui, t: &Tokens, st: &mut State, service: &Service) {
    ui.add_space(6.0);
    if key(app, service).is_some() {
        ui.label(RichText::new(tl!("Your key is saved.")).font(theme::regular(12.0)).color(t.text_muted));
        if ui.button(tl!("Remove my API key")).clicked() {
            forget_key(app, service);
        }
        return;
    }
    let key_title = if service.custom() { tl!("API key (if the service asks for one)") } else { tl!("API key") };
    let key_label = ui.label(RichText::new(key_title).font(theme::regular(12.0)).color(t.text_muted));
    ui.add(widgets::line(&mut st.key_draft).password(true).desired_width(ui.available_width()).hint_text(tl!("Paste your API key")))
        .labelled_by(key_label.id);
    if !st.key_draft.trim().is_empty() {
        ui.add_space(4.0);
        if widgets::pill_button(ui, tl!("Save key"), true).clicked() {
            match save_key(app, service, &st.key_draft) {
                Ok(()) => st.key_draft.clear(),
                Err(e) => st.log.push(Entry::Note(e)),
            }
        }
    }
}

fn privacy(ui: &mut Ui, t: &Tokens, service: &Service) {
    let text = match service {
        Service::Claude => tl!("Your questions and extracted PDF text go to Anthropic under your API account. Claude is a trademark of Anthropic, PBC. Folio is an independent app, not made or endorsed by Anthropic.").to_owned(),
        s if s.local() => tl!("Your questions and extracted PDF text go to the local model on this computer; nothing leaves it.").to_owned(),
        Service::Other { provider, .. } if let Some(p) = preset(provider).filter(|p| !p.company.is_empty()) => crate::i18n::fmt(
            tl!("Your questions and extracted PDF text go to {company} under your account there. {name} is a trademark of {company}. Folio is an independent app, not made or endorsed by {company}."),
            &[("company", p.company), ("name", p.name)],
        ),
        Service::Other { address, .. } if address.is_empty() => tl!("Your questions and extracted PDF text go to the service you configure here.").to_owned(),
        Service::Other { address, .. } => crate::i18n::fmt(
            tl!("Your questions and extracted PDF text go to the service at {address} under your account there."),
            &[("address", address)],
        ),
    };
    ui.add(egui::Label::new(RichText::new(text).font(theme::regular(11.0)).color(t.text_muted)).wrap());
}

fn spending_bar(app: &PdfCraftApp, ui: &mut Ui, t: &Tokens) {
    let service = Service::of(app);
    let (conv, sess) = shared(ui.ctx()).lock().map_or((Usage::default(), Usage::default()), |st| (st.conversation_usage, st.session_usage));
    let amount = if sess.requests == 0 {
        format_usd(0.0)
    } else if service.local() && sess.estimated_usd == 0.0 && sess.unpriced_tokens == 0 {
        format!("{} ({})", format_usd(0.0), tl!("local"))
    } else if sess.unpriced_tokens > 0 && sess.estimated_usd == 0.0 {
        "—".to_owned()
    } else if sess.unpriced_tokens > 0 {
        format!("~{}+", format_usd(sess.estimated_usd))
    } else {
        format!("~{}", format_usd(sess.estimated_usd))
    };
    let tokens_line = if sess.requests == 0 {
        tl!("No usage yet").to_owned()
    } else {
        crate::i18n::fmt(
            tl!("{in_tok} in · {out_tok} out"),
            &[("in_tok", &format_tokens(sess.total_input())), ("out_tok", &format_tokens(sess.output_tokens))],
        )
    };
    let tip = crate::i18n::fmt(
        tl!(
            "This chat: {chat_cost} ({chat_in} in · {chat_out} out)\nSession: {sess_cost} across {reqs} replies\nUSD figures are estimates based on list API rates."
        ),
        &[
            ("chat_cost", &format_usd(conv.estimated_usd)),
            ("chat_in", &format_tokens(conv.total_input())),
            ("chat_out", &format_tokens(conv.output_tokens)),
            ("sess_cost", &format_usd(sess.estimated_usd)),
            ("reqs", &sess.requests.to_string()),
        ],
    );
    let line_rect = ui.available_rect_before_wrap();
    ui.painter().line_segment([pos2(line_rect.left(), line_rect.top()), pos2(line_rect.right(), line_rect.top())], Stroke::new(1.0, t.divider));
    let frame = egui::Frame::NONE.inner_margin(Margin::symmetric(2, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(tl!("Estimated spend")).font(theme::regular(11.5)).color(t.text_muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(amount).font(theme::semibold(12.0)).color(t.text));
            });
        });
        ui.label(RichText::new(tokens_line).font(theme::regular(10.5)).color(t.text_muted));
    });
    frame.response.on_hover_text(tip);
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_PDF: &[u8] = b"%PDF-1.7
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >> endobj
4 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj
5 0 obj << /Length 44 >> stream
BT /F1 14 Tf 72 700 Td (Hello Folio PDF) Tj ET
endstream endobj
trailer << /Root 1 0 R >>
%%EOF";

    fn open_test_app() -> PdfCraftApp {
        let mut app = PdfCraftApp::new();
        app.open_bytes("test.pdf", None, TEST_PDF.to_vec()).expect("test pdf opens");
        app
    }

    #[test]
    fn proposals_wait_for_apply_or_reject_in_claude_format() {
        for apply_them in [false, true] {
            let mut app = open_test_app();
            let ctx = egui::Context::default();
            let shared = shared(&ctx);
            let reply = json!({
                "stop_reason": "tool_use",
                "content": [
                    {"type": "text", "text": "I'll set the PDF title."},
                    {"type": "tool_use", "id": "t1", "name": "propose_changes", "input": {
                        "summary": "Set title",
                        "changes": [{
                            "explanation": "Set document title",
                            "steps": [{"action": "set_properties", "params": {"title": "Updated PDF"}}]
                        }]
                    }}
                ]
            });
            let (tx, rx) = channel();
            tx.send(Ok(reply)).unwrap();
            shared.lock().unwrap().pending = Some(rx);
            tick(&mut app, &ctx);

            let (_, doc_id) = app.active_ids().unwrap();
            assert_eq!(app.session.get(doc_id).unwrap().info.title, None);
            let mut st = shared.lock().unwrap();
            assert!(st.approval.is_some());
            decide(&mut app, &mut st, apply_them);
            let expected = if apply_them { Some("Updated PDF") } else { None };
            assert_eq!(app.session.get(doc_id).unwrap().info.title.as_deref(), expected);
            let last = st.messages.last().unwrap();
            assert_eq!(last["content"][0]["tool_use_id"], "t1");
            assert!(st.approval.is_none());
        }
    }

    #[test]
    fn openai_proposals_answer_as_tool_messages_and_hold_second_proposal() {
        let mut app = open_test_app();
        let ctx = egui::Context::default();
        let shared = shared(&ctx);
        let args = json!({
            "summary": "Bookmark page 1",
            "changes": [{"explanation": "Add bookmark", "steps": [{"action": "add_bookmark", "params": {"title": "Start", "page": 1}}]}]
        })
        .to_string();
        let reply = json!({
            "choices": [{
                "finish_reason": "tool_calls",
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [
                        {"id": "c1", "type": "function", "function": {"name": "propose_changes", "arguments": args}},
                        {"id": "c2", "type": "function", "function": {"name": "propose_changes", "arguments": args}},
                        {"id": "c3", "type": "function", "function": {"name": "read_document", "arguments": "{"}}
                    ]
                }
            }]
        });
        let (tx, rx) = channel();
        tx.send(Ok(reply)).unwrap();
        {
            let mut st = shared.lock().unwrap();
            st.service = Service::Other { provider: "other", address: LOCAL_ADDRESS.into(), model: "llama".into() };
            st.pending = Some(rx);
        }
        tick(&mut app, &ctx);
        let mut st = shared.lock().unwrap();
        assert_eq!(st.approval.as_ref().map(|a| a.tool_use_id.as_str()), Some("c1"));
        decide(&mut app, &mut st, true);

        let (_, doc_id) = app.active_ids().unwrap();
        assert_eq!(app.session.get(doc_id).unwrap().info.outline.len(), 1);
        let tool_msgs: Vec<&Value> = st.messages.iter().filter(|m| m["role"] == "tool").collect();
        assert_eq!(tool_msgs.len(), 3);
        assert!(tool_msgs.iter().any(|m| m["tool_call_id"] == "c2" && m["content"].as_str().is_some_and(|c| c.starts_with("Error"))));
        assert!(tool_msgs.iter().any(|m| m["tool_call_id"] == "c3" && m["content"].as_str().is_some_and(|c| c.starts_with("Error"))));
    }

    #[test]
    fn spending_tracks_claude_openai_and_local_zero() {
        let mut app = open_test_app();
        let ctx = egui::Context::default();
        let shared = shared(&ctx);
        let claude_reply = json!({
            "stop_reason": "end_turn",
            "content": [{"type": "text", "text": "Done"}],
            "usage": {"input_tokens": 2000, "output_tokens": 500, "cache_read_input_tokens": 1000}
        });
        let (tx, rx) = channel();
        tx.send(Ok(claude_reply)).unwrap();
        {
            let mut st = shared.lock().unwrap();
            st.claude_model = "claude-sonnet-5-5".into();
            st.pending = Some(rx);
        }
        tick(&mut app, &ctx);
        {
            let st = shared.lock().unwrap();
            assert_eq!(st.session_usage.requests, 1);
            assert_eq!(st.session_usage.total_input(), 3000);
            assert_eq!(st.session_usage.output_tokens, 500);
            // Sonnet 5.5: $2 per million in, $10 per million out, $0.10 per million cache read.
            let want = (2000.0 * 2.0 + 500.0 * 10.0 + 1000.0 * 0.10) / 1_000_000.0;
            assert!((st.session_usage.estimated_usd - want).abs() < 1e-12, "got {}", st.session_usage.estimated_usd);
        }

        let local_reply = json!({
            "choices": [{"finish_reason": "stop", "message": {"role": "assistant", "content": "Hi"}}],
            "usage": {"prompt_tokens": 1500, "completion_tokens": 250}
        });
        let (tx2, rx2) = channel();
        tx2.send(Ok(local_reply)).unwrap();
        {
            let mut st = shared.lock().unwrap();
            st.service = Service::Other { provider: "other", address: LOCAL_ADDRESS.into(), model: "llama".into() };
            st.pending = Some(rx2);
        }
        let before = shared.lock().unwrap().session_usage.estimated_usd;
        tick(&mut app, &ctx);
        let st = shared.lock().unwrap();
        assert_eq!(st.session_usage.requests, 2);
        assert_eq!(st.session_usage.total_input(), 4500);
        assert_eq!(st.session_usage.output_tokens, 750);
        assert!((st.session_usage.estimated_usd - before).abs() < 1e-9);
        assert_eq!(format_usd(0.0), "$0.00");
        assert_eq!(format_usd(0.0042), "$0.0042");
        assert_eq!(format_usd(1.246), "$1.25");
        assert_eq!(format_tokens(4500), "4.5k");
    }

    #[test]
    fn spend_uses_claude_list_prices_and_leaves_other_services_unpriced() {
        let turn = TurnUsage { input_tokens: 1_000_000, output_tokens: 100_000, ..TurnUsage::default() };
        let cost = |service: &Service, model: &str| estimate_cost(service, model, &turn);
        // Sonnet 5.5: $2 per million in, $10 per million out.
        assert!((cost(&Service::Claude, "claude-sonnet-5-5").unwrap() - 3.0).abs() < 1e-9);
        assert!((cost(&Service::Claude, "claude-opus-5-5").unwrap() - 6.0).abs() < 1e-9);
        assert!((cost(&Service::Claude, "claude-haiku-5-5").unwrap() - 0.15).abs() < 1e-9);
        assert!((cost(&Service::Claude, "claude-fable-5-2").unwrap() - 12.0).abs() < 1e-9);
        assert!((cost(&Service::Claude, "").unwrap() - 6.0).abs() < 1e-9, "no pick means Opus 5.5");
        let cached = TurnUsage { cache_read_tokens: 1_000_000, cache_write_tokens: 1_000_000, ..TurnUsage::default() };
        assert!((estimate_cost(&Service::Claude, "claude-opus-5-5", &cached).unwrap() - 5.2).abs() < 1e-9);
        assert_eq!(cost(&Service::Claude, "claude-unknown"), None);
        let openai = Service::Other { provider: "openai", address: "https://api.openai.com/v1".into(), model: "gpt-5".into() };
        assert_eq!(cost(&openai, "gpt-5"), None, "no guessed rates");
        let reported = TurnUsage { reported_usd: Some(0.42), ..turn };
        assert_eq!(estimate_cost(&openai, "gpt-5", &reported), Some(0.42));
    }

    #[test]
    fn claude_requests_ask_for_a_fallback_except_on_haiku() {
        for (model, fallback) in [("claude-opus-5-5", true), ("claude-haiku-5-5", false)] {
            let st = State { claude_model: model.into(), ..State::default() };
            let body = request_body(&st);
            assert_eq!(body["model"], model);
            assert_eq!(body.get("fallbacks").is_some(), fallback, "{model}");
        }
    }

    #[test]
    fn assistant_panel_renders_with_spend_footer_and_accessibility() {
        use egui_kittest::kittest::Queryable;
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_eframe(|_cc| {
            let mut app = open_test_app();
            app.choose_right_panel(Some(crate::RightPanel::Assistant));
            app
        });
        h.run_steps(4);
        assert_eq!(h.state().right, Some(crate::RightPanel::Assistant));
        h.get_by_label("Estimated spend");
    }
}
