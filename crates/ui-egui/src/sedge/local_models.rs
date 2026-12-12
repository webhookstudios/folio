//! Local models: AI models that run on this computer, for the Assistant's "Local model" service. They run through
//! Ollama, the free model runner (the same one Fleece uses), so a model downloaded once serves every app. This module
//! lists the models it has, downloads and removes them through its own interface on this computer
//! (`http://localhost:11434/api/…`), sends the Assistant's requests to it (`chat`), and draws the model list for the
//! Assistant's settings and the download window, in plain egui so the same file serves every Sedge app.
//!
//! Shared by Quill, Plot, Dais and Folio: only the two adapter functions under "This app" differ.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use egui::{Color32, RichText, Sense, Ui};

// ---- This app ----

/// Text in the interface's language.
fn t(s: &'static str) -> String {
    super::assistant::local_tr(s)
}

// ----

/// `template` with each `{name}` replaced.
fn fmt(template: impl Into<String>, args: &[(&str, &str)]) -> String {
    let mut s = template.into();
    for (k, v) in args {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}
/// Where the model runner answers on this computer.
const RUNNER: &str = "http://localhost:11434";

/// A model offered in the download window: its name in the runner, the name shown, what it is good for, about how big
/// the download is, and how much memory a computer wants for it. Only models that tested well with the Assistant are
/// offered (one for 8 GB computers), and only these are listed in its settings: others give a poor experience.
struct Offer {
    id: &'static str,
    name: &'static str,
    about: &'static str,
    size: &'static str,
    memory: u8,
}

const OFFERS: [Offer; 3] = [
    Offer {
        id: "qwen3.5:4b",
        name: "Qwen 3.5 · 4B",
        about: "Works on computers with 8 GB of memory. Fine for short drafts and simple changes.",
        size: "3.3 GB",
        memory: 8,
    },
    Offer {
        id: "qwen3:8b",
        name: "Qwen 3 · 8B",
        about: "Better writing and more reliable changes. The best choice for most computers with 16 GB of memory.",
        size: "5.2 GB",
        memory: 16,
    },
    Offer {
        id: "qwen3:14b",
        name: "Qwen 3 · 14B",
        about: "The best results of these, for computers with 32 GB of memory. Slower.",
        size: "9.3 GB",
        memory: 32,
    },
];

/// A model name as the runner lists it: `llama3.2` and `llama3.2:latest` are the same model.
fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("{id}:latest") }
}

/// The name a model is shown by: the download window's name for one it offers, else the runner's own name.
pub(crate) fn display_name(id: &str) -> String {
    let id = full(id.trim());
    OFFERS.iter().find(|o| o.id == id).map_or_else(|| id.trim_end_matches(":latest").to_string(), |o| o.name.to_string())
}

/// A model the runner has: its name and its size in bytes.
#[derive(Clone)]
struct Installed {
    id: String,
    size: u64,
    /// Whether it can call tools. The Assistant reads and changes the document through tools, so a model that
    /// can't is left out of the list.
    tools: bool,
}

/// A download in progress: bytes so far and in all (over every part the runner fetches), the runner's last word,
/// how it ended (`Some(Ok)` done, `Some(Err)` failed), and the flag that stops it.
#[derive(Default)]
struct Download {
    parts: HashMap<String, (u64, u64)>,
    status: String,
    ended: Option<Result<(), String>>,
    stop: Arc<AtomicBool>,
}

impl Download {
    fn fraction(&self) -> Option<f32> {
        let (done, all) = self.parts.values().fold((0u64, 0u64), |(d, a), (c, t)| (d + c, a + t));
        (all > 0).then(|| (done as f64 / all as f64) as f32)
    }
}

/// What this module knows, shared between the interface and the worker threads.
#[derive(Default)]
struct State {
    /// The runner's models, or why it couldn't be asked; `None` until asked.
    installed: Option<Result<Vec<Installed>, String>>,
    asking: bool,
    downloads: HashMap<String, Download>,
    /// A model being removed, and a message to show under the list.
    removing: Option<String>,
    note: Option<String>,
    window: bool,
}

fn shared(ctx: &egui::Context) -> Arc<Mutex<State>> {
    ctx.data_mut(|d| d.get_temp_mut_or_insert_with(egui::Id::unique("sedge.localModels"), || Arc::new(Mutex::new(State::default()))).clone())
}

/// Asks the runner for its models, on a worker thread.
fn refresh(ctx: &egui::Context) {
    let state = shared(ctx);
    {
        let Ok(mut st) = state.lock() else { return };
        if st.asking {
            return;
        }
        st.asking = true;
    }
    let ctx = ctx.clone();
    spawn(move || {
        let found = list();
        if let Ok(mut st) = state.lock() {
            st.installed = Some(found);
            st.asking = false;
        }
        ctx.request_repaint();
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(f);
}

#[cfg(target_arch = "wasm32")]
fn spawn(f: impl FnOnce() + Send + 'static) {
    f();
}

#[cfg(not(target_arch = "wasm32"))]
fn agent(timeout: Option<u64>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(timeout.map(std::time::Duration::from_secs))
        .timeout_connect(Some(std::time::Duration::from_secs(3)))
        .http_status_as_error(false)
        .max_redirects(0)
        .user_agent("Quill")
        .build()
        .new_agent()
}

/// Why the runner couldn't be reached, in words the user can act on.
fn unreachable() -> String {
    t("Local models need Ollama, the free app that runs them. Install it or start it, then choose Check again.").to_string()
}

#[cfg(not(target_arch = "wasm32"))]
fn list() -> Result<Vec<Installed>, String> {
    let mut response = agent(Some(10)).get(format!("{RUNNER}/api/tags")).call().map_err(|_| unreachable())?;
    let text = response.body_mut().with_config().limit(8 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| unreachable())?;
    let mut models: Vec<Installed> = value["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m["name"].as_str()?.to_string();
            let tools = capabilities(&id).iter().any(|c| c == "tools");
            Some(Installed { id, size: m["size"].as_u64().unwrap_or(0), tools })
        })
        .collect();
    models.sort_by_key(|m| display_name(&m.id).to_lowercase());
    Ok(models)
}

/// What a model can do, as the runner reports it: `tools`, `thinking`, `vision`… Empty when it can't be asked.
#[cfg(not(target_arch = "wasm32"))]
fn capabilities(id: &str) -> Vec<String> {
    let body = serde_json::json!({"model": id}).to_string();
    let Ok(mut response) = agent(Some(10)).post(format!("{RUNNER}/api/show")).header("content-type", "application/json").send(body) else {
        return Vec::new();
    };
    let Ok(text) = response.body_mut().with_config().limit(16 * 1024 * 1024).read_to_string() else { return Vec::new() };
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v["capabilities"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect()))
        .unwrap_or_default()
}

/// How much text the model holds at once (prompt and reply together). The runner's own default is small, and the
/// Assistant's instructions, tools and a document fill it before the model can answer, so it asks for more.
const ROOM: u32 = 20_480;

/// The longest reply a model on this computer may write. A small model can otherwise repeat itself until the room
/// is full, which takes minutes; this is plenty for a short answer or a batch of proposed changes.
const MOST: u32 = 6_144;

/// One Assistant request to a model on this computer, through the runner's own chat (which, unlike its
/// chat-completions address, takes the room to use and can turn off thinking out loud). `body` is a chat-completions
/// request; the answer comes back in the chat-completions shape, so the Assistant reads it like any other service's.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn chat(body: &serde_json::Value) -> Result<serde_json::Value, String> {
    use serde_json::{Value, json};
    let model = body["model"].as_str().unwrap_or_default();
    let history = body["messages"].as_array().map_or(&[][..], Vec::as_slice);
    let tally = Tally::of(history);
    // The runner wants a tool call's arguments as an object, where chat-completions keeps them as text.
    let mut messages: Vec<Value> = history
        .iter()
        .map(|m| {
            let mut m = m.clone();
            if let Some(calls) = m.get_mut("tool_calls").and_then(Value::as_array_mut) {
                for c in calls {
                    if let Some(text) = c["function"]["arguments"].as_str() {
                        c["function"]["arguments"] = serde_json::from_str(text).unwrap_or_else(|_| json!({}));
                    }
                    // Earlier proposals in the flat shape the model is offered (see `flat_tools`).
                    if c["function"]["name"] == "propose_changes" {
                        c["function"]["arguments"] = flatten(c["function"]["arguments"].clone());
                    }
                }
            }
            m
        })
        .collect();
    let names: Vec<String> =
        body["tools"].as_array().into_iter().flatten().filter_map(|t| t["function"]["name"].as_str().map(str::to_string)).collect();
    // A small model works through a big request in parts, by itself: it is told to retry a failing change smaller,
    // told to carry on after a part is applied, and asked for a summary when it has taken many steps.
    let mut wrap_up = false;
    if tally.turns >= MOST_TURNS {
        wrap_up = true;
        messages.push(json!({"role": "user", "content": WRAP_UP}));
    } else if tally.failed_tail {
        if tally.failures >= MOST_FAILURES {
            return Err(t("The model on this computer couldn't make a change that works. Try asking in a simpler way, or choose a bigger model."));
        }
        messages.push(json!({"role": "user", "content": format!("That change didn't work: {}. {SMALLER}", tally.last_error)}));
    }
    let tools = if wrap_up { json!([]) } else { flat_tools(&body["tools"]) };
    let mut nudges = 0;
    // The latest proposal already made, to catch the same one sent again.
    let last_proposal = history.iter().rev().take_while(|m| m["role"] != "user").find_map(|m| {
        m["tool_calls"].as_array()?.iter().find(|c| c["function"]["name"] == "propose_changes").map(|c| {
            let args = c["function"]["arguments"]
                .as_str()
                .and_then(|t| serde_json::from_str::<Value>(t).ok())
                .unwrap_or_else(|| c["function"]["arguments"].clone());
            proposal_key(&flatten(args))
        })
    });
    loop {
        let v = ask_runner(model, &messages, &tools)?;
        let mut content = v["message"]["content"].as_str().unwrap_or_default().to_string();
        let mut native_calls: Vec<Value> = v["message"]["tool_calls"].as_array().cloned().unwrap_or_default();
        if native_calls.is_empty() && echoes_tools(&content) {
            return Err(t(
                "This model answered with its list of tools instead of a reply. Try again, or choose another model under AI service and key.",
            ));
        }
        // A small model sometimes writes its tool call out as text: when the reply is nothing but a call to one of
        // the Assistant's tools, it is read as that call.
        if native_calls.is_empty() {
            let known: Vec<&str> = names.iter().map(String::as_str).collect();
            if let Some(found) = written_calls(&content, &known) {
                native_calls = found;
                content.clear();
            }
        }
        // A model that thinks and then answers nothing is told to carry on; the app would otherwise just stop.
        if native_calls.is_empty() && content.trim().is_empty() {
            if nudges >= 3 {
                return Err(t("The model on this computer didn't answer. Try again, or choose another model."));
            }
            nudges += 1;
            messages.push(json!({"role": "user", "content": if wrap_up { WRAP_UP } else { NO_ANSWER }}));
            continue;
        }
        // The same proposal as the one just made is not shown again: the model is told it is in place.
        let repeat = native_calls.iter().find(|c| c["function"]["name"] == "propose_changes").is_some_and(|c| {
            let args = tidy_changes(unstring(c["function"]["arguments"].clone()));
            last_proposal.as_deref() == Some(proposal_key(&flatten(args)).as_str())
        });
        // A proposal with no steps changes nothing: the model is told so.
        let empty = native_calls.iter().find(|c| c["function"]["name"] == "propose_changes").is_some_and(|c| {
            let args = tidy_changes(unstring(c["function"]["arguments"].clone()));
            flatten(args)["steps"].as_array().is_none_or(Vec::is_empty)
        });
        if empty && nudges < 3 {
            nudges += 1;
            messages.push(json!({"role": "assistant", "content": content, "tool_calls": native_calls}));
            messages.push(json!({"role": "tool", "content": NO_STEPS}));
            continue;
        }
        if repeat && nudges < 2 {
            nudges += 1;
            messages.push(json!({"role": "assistant", "content": content, "tool_calls": native_calls}));
            messages.push(json!({"role": "tool", "content": ALREADY_DONE}));
            continue;
        }
        // Instead of asking the user whether to go on, or only saying what it will do, the model is told to do it.
        if native_calls.is_empty() && !wrap_up && nudges == 0 {
            let nudge = if tally.applied > 0 && tally.applied < MOST_PARTS && !tally.rejected_last && offers_more(&content) {
                Some(CARRY_ON)
            } else if tally.applied == 0 && tally.turns < 3 && announces(&content) {
                Some(DO_IT)
            } else {
                None
            };
            if let Some(n) = nudge {
                nudges += 1;
                messages.push(json!({"role": "assistant", "content": content}));
                messages.push(json!({"role": "user", "content": n}));
                continue;
            }
        }
        let calls: Vec<Value> = native_calls
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let mut fixed = unstring(c["function"]["arguments"].clone());
                if c["function"]["name"] == "propose_changes" {
                    fixed = tidy_changes(fixed);
                }
                json!({
                    "id": format!("call_{i}"),
                    "type": "function",
                    "function": {"name": c["function"]["name"], "arguments": if fixed.is_string() { fixed.clone() } else { json!(fixed.to_string()) }},
                })
            })
            .collect();
        let finish = if !calls.is_empty() {
            "tool_calls"
        } else if v["done_reason"] == "length" {
            "length"
        } else {
            "stop"
        };
        let mut message = json!({"role": "assistant", "content": plain(&content)});
        if !calls.is_empty() {
            message["tool_calls"] = json!(calls);
        }
        return Ok(json!({
            "choices": [{"index": 0, "message": message, "finish_reason": finish}],
            "usage": {"prompt_tokens": v["prompt_eval_count"], "completion_tokens": v["eval_count"]},
        }));
    }
}

/// Most steps on one question before the model is asked to stop and sum up.
const MOST_TURNS: usize = 24;
/// Most failed changes on one question before the model is stopped.
const MOST_FAILURES: usize = 10;
/// Most parts the model is told to carry on through by itself; after that it may ask the user.
const MOST_PARTS: usize = 8;
const CARRY_ON: &str = "If anything I asked for is still missing, carry on with it now, the same way, with propose_changes, without asking me. If everything I asked for is done, don't add extras: just sum up what you did in one or two sentences.";
const DO_IT: &str = "Go ahead and do it now with propose_changes, one small part at a time.";
const SMALLER: &str = "Try again with a smaller change: just the next part, with a few steps, using only the commands named in your instructions.";
const NO_ANSWER: &str =
    "You didn't answer. Carry on: do the next part with propose_changes, or if everything is done, sum up in one or two sentences.";
const NO_STEPS: &str = "Error: that proposal had no steps, so it would change nothing. Propose the next part again with its steps listed.";
const ALREADY_DONE: &str =
    "That change is already in place; don't make it again. Go on with the next part, or if everything is done, sum up in one or two sentences.";
const WRAP_UP: &str = "Stop here. In one or two sentences, say what you did and what is left to do.";

/// One request to the runner's chat; the answer as the runner gives it, or an error in words the user can act on.
#[cfg(not(target_arch = "wasm32"))]
fn ask_runner(model: &str, messages: &[serde_json::Value], tools: &serde_json::Value) -> Result<serde_json::Value, String> {
    use serde_json::{Value, json};
    let mut native =
        json!({"model": model, "messages": messages, "tools": tools, "stream": false, "options": {"num_ctx": ROOM, "num_predict": MOST}});
    // Thinking out loud first made small models answer with nothing far more often in testing, and took minutes;
    // models that can think are asked not to.
    if capabilities(model).iter().any(|c| c == "thinking") {
        native["think"] = json!(false);
    }
    // The runner answers 500 when it can't read the model's own tool call; asking again usually works.
    let mut tries = 0;
    let mut response = loop {
        let sent = agent(Some(600)).post(format!("{RUNNER}/api/chat")).header("content-type", "application/json").send(native.to_string());
        match sent {
            Ok(r) if r.status().as_u16() == 500 && tries < 2 => tries += 1,
            other => break other,
        }
    }
    .map_err(|_| t("The model on this computer couldn't be reached. Make sure Ollama is running, then try again."))?;
    let status = response.status().as_u16();
    let text = response.body_mut().with_config().limit(32 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|_| t("The model on this computer sent an answer that couldn't be read."))?;
    if status == 200 {
        return Ok(v);
    }
    let e = v["error"].as_str().unwrap_or_default();
    Err(if status == 404 {
        t("That model isn't on this computer any more. Choose another under AI service and key.")
    } else if e.contains("does not support tools") {
        t("This model can't make changes. Choose another under AI service and key.")
    } else {
        fmt(t("The model on this computer couldn't answer: {error}"), &[("error", e)])
    })
}

/// Whether a reply offers to do more ("Would you like me to continue?") instead of doing it.
fn offers_more(text: &str) -> bool {
    let l = text.to_lowercase();
    [
        "would you like",
        "shall i",
        "should i",
        "do you want",
        "want me to",
        "next, i",
        "next i",
        "i'll continue",
        "continue with",
        "let me know if",
        "next step",
        "next part",
        "next section",
    ]
    .iter()
    .any(|p| l.contains(p))
}

/// Whether a reply only says what the model is about to do ("I'll create…", "Let me…") without doing it.
fn announces(text: &str) -> bool {
    let l = text.to_lowercase();
    !l.contains('?') && ["i'll ", "i will ", "let me ", "let's ", "i'm going to ", "i am going to "].iter().any(|p| l.contains(p))
}

/// `text` read as a JSON list or object, also when a small model wrote it the Python way (single quotes,
/// `True`/`False`/`None`); `None` when it is neither.
fn loose_json(text: &str) -> Option<serde_json::Value> {
    let t = text.trim();
    let strict = serde_json::from_str::<serde_json::Value>(t).ok();
    let found = strict.or_else(|| {
        let swapped = t.replace('\'', "\"").replace("True", "true").replace("False", "false").replace("None", "null");
        serde_json::from_str::<serde_json::Value>(&swapped).ok()
    })?;
    (found.is_array() || found.is_object()).then_some(found)
}

/// propose_changes' arguments in the shape the Assistant reads: a change that is a bare step (an action or command
/// with no steps of its own, as small models sometimes send) is gathered with the other bare steps into one change.
fn tidy_changes(mut args: serde_json::Value) -> serde_json::Value {
    use serde_json::{Map, Value, json};
    // The flat shape: a summary and the steps, as one change.
    if args.get("changes").is_none() && args.get("steps").is_some() {
        let steps = args.get("steps").cloned().unwrap_or_default();
        let explanation = args.get("summary").cloned().unwrap_or_else(|| json!(""));
        args["changes"] = json!([{"explanation": explanation, "steps": steps}]);
        if let Some(map) = args.as_object_mut() {
            map.remove("steps");
        }
    }
    // A single change, not in a list.
    if args.get("changes").is_some_and(Value::is_object) {
        args["changes"] = json!([args["changes"].clone()]);
    }
    let Some(items) = args.get("changes").and_then(Value::as_array).cloned() else { return args };
    // A step with its details beside the command instead of under params.
    let fix_step = |step: Value| -> Value {
        let Value::Object(map) = step else { return step };
        let mut out = Map::new();
        let mut params = map.get("params").and_then(Value::as_object).cloned().unwrap_or_default();
        for (k, v) in map {
            match k.as_str() {
                "command" | "action" => {
                    out.insert(k, v);
                }
                "params" => {}
                _ => {
                    params.insert(k, v);
                }
            }
        }
        out.insert("params".into(), Value::Object(params));
        Value::Object(out)
    };
    let is_step = |c: &Value| c.get("steps").is_none() && (c.get("action").is_some() || c.get("command").is_some());
    let summary = args.get("summary").and_then(Value::as_str).unwrap_or_default().to_string();
    let (bare, rest): (Vec<Value>, Vec<Value>) = items.into_iter().partition(is_step);
    let mut changes: Vec<Value> = rest
        .into_iter()
        .map(|mut c| {
            if c.get("steps").is_some_and(Value::is_object) {
                c["steps"] = json!([c["steps"].clone()]);
            }
            let steps: Vec<Value> = c["steps"].as_array().cloned().unwrap_or_default().into_iter().map(fix_step).collect();
            c["steps"] = Value::Array(steps);
            if !c.get("explanation").is_some_and(Value::is_string) {
                c["explanation"] = json!(summary.clone());
            }
            c
        })
        .collect();
    if !bare.is_empty() {
        changes.insert(0, json!({"explanation": summary.clone(), "steps": bare.into_iter().map(fix_step).collect::<Vec<_>>()}));
    }
    if !args.get("summary").is_some_and(Value::is_string) {
        let first = changes.first().and_then(|c| c["explanation"].as_str()).unwrap_or("Changes").to_string();
        args["summary"] = json!(first);
    }
    args["changes"] = Value::Array(changes);
    args
}

/// The tools with propose_changes made flatter for a small model: a summary and one list of steps, instead of
/// changes that each hold their own steps. Small models often lose a bracket in the deeper shape, which makes the whole
/// proposal unreadable. `tidy_changes` turns the flat shape back into the one the app reads.
fn flat_tools(tools: &serde_json::Value) -> serde_json::Value {
    use serde_json::{Value, json};
    let list: Vec<Value> = tools
        .as_array()
        .into_iter()
        .flatten()
        .map(|tool| {
            let f = &tool["function"];
            if f["name"] != "propose_changes" {
                return tool.clone();
            }
            let steps = f["parameters"]["properties"]["changes"]["items"]["properties"]["steps"].clone();
            let steps = if steps.is_object() { steps } else { json!({"type": "array", "items": {"type": "object"}}) };
            json!({"type": "function", "function": {
                "name": "propose_changes",
                "description": format!("{} Give a one-sentence summary and the steps, in order.", f["description"].as_str().unwrap_or_default()),
                "parameters": {"type": "object", "required": ["summary", "steps"], "properties": {
                    "summary": {"type": "string", "description": "One sentence on what the changes do."},
                    "steps": steps,
                }},
            }})
        })
        .collect();
    Value::Array(list)
}

/// What makes two proposals the same: their summary (ignoring case and spacing) or their steps.
fn proposal_key(flat: &serde_json::Value) -> String {
    let summary = flat["summary"].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    if summary.is_empty() { flat["steps"].to_string() } else { summary }
}

/// A proposal in the flat shape: its summary and all its steps in one list.
fn flatten(args: serde_json::Value) -> serde_json::Value {
    use serde_json::{Value, json};
    let Some(changes) = args.get("changes").and_then(Value::as_array) else { return args };
    let steps: Vec<Value> = changes.iter().flat_map(|c| c["steps"].as_array().cloned().unwrap_or_default()).collect();
    json!({"summary": args["summary"].clone(), "steps": steps})
}

/// Where the model stands on the user's latest question: its steps since, the parts applied, its failed changes, and
/// whether the last result failed or was a rejection.
#[derive(Debug, Default)]
struct Tally {
    turns: usize,
    applied: usize,
    failures: usize,
    failed_tail: bool,
    rejected_last: bool,
    last_error: String,
}

impl Tally {
    fn of(messages: &[serde_json::Value]) -> Self {
        // Newest first, back to the user's latest message.
        let since: Vec<&serde_json::Value> = messages.iter().rev().take_while(|m| m["role"] != "user").collect();
        let results: Vec<&str> = since.iter().filter(|m| m["role"] == "tool").filter_map(|m| m["content"].as_str()).collect();
        let failed = |r: &str| r.starts_with("Error:") || r.contains("\"applied\":false");
        Tally {
            turns: since.iter().filter(|m| m["role"] == "assistant").count(),
            applied: results.iter().filter(|r| r.contains("\"applied\":true")).count(),
            failures: results.iter().filter(|r| failed(r)).count(),
            failed_tail: results.first().is_some_and(|r| failed(r)),
            rejected_last: results.first().is_some_and(|r| r.contains("rejected")),
            last_error: results
                .iter()
                .find(|r| failed(r))
                .map_or_else(String::new, |r| r.trim_start_matches("Error:").trim().chars().take(300).collect()),
        }
    }
}

/// Whether a reply is the model's own tool list echoed back (a list of function definitions) rather than an answer.
fn echoes_tools(text: &str) -> bool {
    let t = text.trim();
    let t = t.strip_prefix("```json").or_else(|| t.strip_prefix("```")).map_or(t, |r| r.trim_end().trim_end_matches("```")).trim();
    let Some(v) = loose_json(t) else { return false };
    let items = v.as_array().cloned().unwrap_or_else(|| vec![v]);
    !items.is_empty()
        && items.iter().all(|i| {
            let f = if i["function"].is_object() { &i["function"] } else { i };
            f["name"].is_string() && (f["parameters"]["properties"].is_object() || f["properties"].is_object() || i["type"] == "function")
        })
}

/// A reply without Markdown's emphasis and heading marks, which the Assistant shows as plain text.
fn plain(text: &str) -> String {
    text.lines()
        .map(|l| {
            let l = l.replace("**", "").replace("__", "");
            let trimmed = l.trim_start();
            if trimmed.starts_with('#') { trimmed.trim_start_matches('#').trim_start().to_string() } else { l }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A tool call's arguments with the parts that should be lists or objects (`changes`, `steps`, `params`) read from
/// text when a small model wrote them as text, as Llama 3.2 does. Other text, such as the words to insert, is kept.
fn unstring(v: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match v {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, val)| {
                    let val = match val {
                        Value::String(text) if matches!(k.as_str(), "changes" | "steps" | "params") => {
                            loose_json(&text).unwrap_or(Value::String(text))
                        }
                        other => other,
                    };
                    (k, unstring(val))
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(unstring).collect()),
        other => other,
    }
}

/// Tool calls written out as text, as `{"name": …, "arguments"|"parameters": {…}}` (alone, in a list, or in a code
/// fence), when every one names one of `names`; `None` when the text is anything else.
fn written_calls(text: &str, names: &[&str]) -> Option<Vec<serde_json::Value>> {
    use serde_json::{Value, json};
    let t = text.trim();
    let t = t.strip_prefix("```json").or_else(|| t.strip_prefix("```")).map_or(t, |r| r.trim_end().trim_end_matches("```")).trim();
    let v: Value = serde_json::from_str(t).ok()?;
    let items = match v {
        Value::Array(a) => a,
        o @ Value::Object(_) => vec![o],
        _ => return None,
    };
    let calls: Vec<Value> = items
        .iter()
        .map(|i| {
            let f = if i.get("function").is_some_and(Value::is_object) { &i["function"] } else { i };
            let name = f["name"].as_str().filter(|n| names.contains(n))?;
            let args = f.get("arguments").or_else(|| f.get("parameters")).cloned().unwrap_or_else(|| json!({}));
            let args = match args {
                Value::String(s) => serde_json::from_str(&s).unwrap_or_else(|_| json!({})),
                a => a,
            };
            // A tool's own definition (its parameters schema) echoed back is not a call.
            if args.get("type") == Some(&json!("object")) && args.get("properties").is_some() {
                return None;
            }
            Some(json!({"function": {"name": name, "arguments": args}}))
        })
        .collect::<Option<Vec<_>>>()?;
    (!calls.is_empty()).then_some(calls)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn chat(_body: &serde_json::Value) -> Result<serde_json::Value, String> {
    Err(t("The Assistant is only available in the desktop app.").to_string())
}

#[cfg(target_arch = "wasm32")]
fn list() -> Result<Vec<Installed>, String> {
    Err(t("The Assistant is only available in the desktop app.").to_string())
}

/// Downloads `id` on a worker thread, reading the runner's progress as it streams.
fn download(ctx: &egui::Context, id: &str) {
    let id = full(id.trim());
    let state = shared(ctx);
    let stop = Arc::new(AtomicBool::new(false));
    {
        let Ok(mut st) = state.lock() else { return };
        if st.downloads.get(&id).is_some_and(|d| d.ended.is_none()) {
            return;
        }
        st.note = None;
        st.downloads.insert(id.clone(), Download { stop: stop.clone(), status: t("Starting…").to_string(), ..Download::default() });
    }
    let ctx = ctx.clone();
    spawn(move || {
        let ended = pull(&id, &stop, &state, &ctx);
        if let Ok(mut st) = state.lock()
            && let Some(d) = st.downloads.get_mut(&id)
        {
            d.ended = Some(ended);
        }
        ctx.request_repaint();
        refresh(&ctx);
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn pull(id: &str, stop: &AtomicBool, state: &Arc<Mutex<State>>, ctx: &egui::Context) -> Result<(), String> {
    use std::io::BufRead as _;
    let body = serde_json::json!({"model": id, "stream": true}).to_string();
    let response = agent(None).post(format!("{RUNNER}/api/pull")).header("content-type", "application/json").send(body).map_err(|_| unreachable())?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(fmt(t("The download couldn't start (status {status})."), &[("status", &status.to_string())]));
    }
    let reader = std::io::BufReader::new(response.into_body().into_reader());
    for line in reader.lines() {
        if stop.load(Ordering::Relaxed) {
            return Err(t("Stopped.").to_string());
        }
        let Ok(line) = line else { return Err(t("The download was cut off. Try again.").to_string()) };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        if let Some(e) = v["error"].as_str() {
            return Err(e.to_string());
        }
        if let Ok(mut st) = state.lock()
            && let Some(d) = st.downloads.get_mut(id)
        {
            d.status = v["status"].as_str().unwrap_or_default().to_string();
            if let (Some(digest), Some(total)) = (v["digest"].as_str(), v["total"].as_u64()) {
                d.parts.insert(digest.to_string(), (v["completed"].as_u64().unwrap_or(0), total));
            }
        }
        ctx.request_repaint();
        if v["status"] == "success" {
            return Ok(());
        }
    }
    Err(t("The download ended early. Try again.").to_string())
}

#[cfg(target_arch = "wasm32")]
fn pull(_id: &str, _stop: &AtomicBool, _state: &Arc<Mutex<State>>, _ctx: &egui::Context) -> Result<(), String> {
    Err(t("The Assistant is only available in the desktop app.").to_string())
}

/// Removes `id` from the runner, on a worker thread.
fn remove(ctx: &egui::Context, id: &str) {
    let id = id.to_string();
    let state = shared(ctx);
    if let Ok(mut st) = state.lock() {
        st.removing = Some(id.clone());
        st.note = None;
    }
    let ctx = ctx.clone();
    spawn(move || {
        let result = delete(&id);
        if let Ok(mut st) = state.lock() {
            st.removing = None;
            st.downloads.remove(&id);
            if let Err(e) = result {
                st.note = Some(e);
            }
        }
        refresh(&ctx);
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn delete(id: &str) -> Result<(), String> {
    let body = serde_json::json!({"model": id}).to_string();
    let response = agent(Some(30))
        .delete(format!("{RUNNER}/api/delete"))
        .force_send_body()
        .header("content-type", "application/json")
        .send(body)
        .map_err(|_| unreachable())?;
    match response.status().as_u16() {
        200 => Ok(()),
        s => Err(fmt(t("The model couldn't be removed (status {status})."), &[("status", &s.to_string())])),
    }
}

#[cfg(target_arch = "wasm32")]
fn delete(_id: &str) -> Result<(), String> {
    Err(t("The Assistant is only available in the desktop app.").to_string())
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

/// The colours the model list and the download window paint with, from the app's theme.
#[derive(Clone, Copy)]
pub(crate) struct Ink {
    pub(crate) text: Color32,
    pub(crate) muted: Color32,
    pub(crate) accent: Color32,
    pub(crate) on_accent: Color32,
    pub(crate) soft: Color32,
    pub(crate) hover: Color32,
}

/// The marker's colours: warm gold, a deep one on a light theme and a bright one on a dark theme.
fn marker_colors(ink: Ink) -> (Color32, Color32) {
    let light_text = u32::from(ink.text.r()) + u32::from(ink.text.g()) + u32::from(ink.text.b()) > 384;
    if light_text {
        (Color32::from_rgb(0x4a, 0x3d, 0x1e), Color32::from_rgb(0xe8, 0xc2, 0x7a))
    } else {
        (Color32::from_rgb(0xf6, 0xec, 0xd6), Color32::from_rgb(0x9a, 0x73, 0x20))
    }
}

/// The marker of a model on this computer: a small chip in warm gold, centred at `c`.
pub(crate) fn paint_marker(ui: &Ui, ink: Ink, c: egui::Pos2) {
    let (bg, fg) = marker_colors(ink);
    let p = ui.painter();
    p.rect_filled(egui::Rect::from_center_size(c, egui::vec2(18.0, 18.0)), 5.0, bg);
    let stroke = egui::Stroke::new(1.3, fg);
    p.rect_stroke(egui::Rect::from_center_size(c, egui::vec2(8.0, 8.0)), 1.5, stroke, egui::StrokeKind::Middle);
    p.rect_filled(egui::Rect::from_center_size(c, egui::vec2(3.0, 3.0)), 0.5, fg);
    for d in [-2.0, 2.0] {
        for (a, b) in [(egui::vec2(d, -4.0), egui::vec2(d, -6.5)), (egui::vec2(d, 4.0), egui::vec2(d, 6.5))] {
            p.line_segment([c + a, c + b], stroke);
            p.line_segment([c + egui::vec2(a.y, a.x), c + egui::vec2(b.y, b.x)], stroke);
        }
    }
}

/// The marker followed by `text` on one line, for the Assistant's "Using …" line.
pub(crate) fn marked_label(ui: &mut Ui, ink: Ink, text: &str, size: f32, color: Color32) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(20.0, 18.0), Sense::hover());
        paint_marker(ui, ink, rect.center());
        ui.label(RichText::new(text).size(size).color(color));
    });
}

/// A flat full-width row with a leading sign, for "Download a model…", "Get Ollama" and "Check again".
fn link_row(ui: &mut Ui, ink: Ink, sign: &str, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 6.0, ink.hover);
    }
    ui.painter().text(
        egui::pos2(rect.left() + 16.0, rect.center().y),
        egui::Align2::CENTER_CENTER,
        sign,
        egui::FontId::proportional(14.0),
        ink.accent,
    );
    ui.painter().text(egui::pos2(rect.left() + 32.0, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(12.5), ink.text);
    response
}

fn button(ui: &mut Ui, ink: Ink, label: &str, primary: bool, enabled: bool) -> egui::Response {
    let text = RichText::new(label).size(12.5).color(if primary { ink.on_accent } else { ink.text });
    let b = egui::Button::new(text).corner_radius(6.0).min_size(egui::vec2(76.0, 26.0));
    let b = if primary { b.fill(ink.accent) } else { b };
    ui.add_enabled(enabled, b)
}

/// The models on this computer that can use the Assistant's tools, as a list to choose from, then a row that opens
/// the download window. Picks the first recommended model when none is chosen yet. `model` is the Assistant's model.
pub(crate) fn picker(ui: &mut Ui, ink: Ink, model: &mut String) {
    let ctx = ui.ctx().clone();
    let state = shared(&ctx);
    if state.lock().is_ok_and(|st| st.installed.is_none()) {
        refresh(&ctx);
    }
    let Ok(st) = state.lock() else { return };
    let installed = st.installed.clone();
    let asking = st.asking;
    drop(st);
    ui.label(RichText::new(t("Model")).size(12.0).color(ink.muted));
    match installed {
        None => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(12.0).color(ink.accent));
                ui.add_space(6.0);
                ui.label(RichText::new(t("Looking for models on this computer…")).size(11.5).color(ink.muted));
            });
        }
        Some(Err(e)) => {
            ui.add(egui::Label::new(RichText::new(e).size(12.0).color(ink.text)).wrap());
            ui.add_space(4.0);
            if link_row(ui, ink, "↗", &t("Get Ollama")).clicked() {
                ctx.open_url(egui::OpenUrl::new_tab("https://ollama.com/download"));
            }
            if link_row(ui, ink, "↻", &if asking { t("Checking…") } else { t("Check again") }).clicked() {
                refresh(&ctx);
            }
            return;
        }
        Some(Ok(all)) => {
            let models: Vec<Installed> = all.into_iter().filter(|m| m.tools && OFFERS.iter().any(|o| o.id == full(&m.id))).collect();
            if models.is_empty() {
                ui.add(egui::Label::new(RichText::new(t("No models yet. Download one to start.")).size(12.0).color(ink.muted)).wrap());
            } else if model.trim().is_empty() || !models.iter().any(|m| full(&m.id) == full(model)) {
                // The first recommended model this computer has, else the first it has.
                let best = OFFERS.iter().find_map(|o| models.iter().find(|m| full(&m.id) == o.id)).unwrap_or(&models[0]);
                *model = best.id.clone();
            }
            for m in &models {
                if model_row(ui, ink, &m.id, &gigabytes(m.size), full(&m.id) == full(model)).clicked() {
                    *model = m.id.clone();
                }
            }
        }
    }
    ui.add_space(2.0);
    if link_row(ui, ink, "+", &t("Download a model…")).clicked()
        && let Ok(mut st) = state.lock()
    {
        st.window = true;
    }
}

/// One model in the list: the marker, its name and its size; the chosen one is tinted.
fn model_row(ui: &mut Ui, ink: Ink, id: &str, size: &str, chosen: bool) -> egui::Response {
    let name = display_name(id);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, chosen, format!("{name}, {size}")));
    let fill = if chosen {
        ink.soft
    } else if response.hovered() {
        ink.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    if response.has_focus() {
        ui.painter().rect_stroke(rect, 6.0, egui::Stroke::new(1.5, ink.accent), egui::StrokeKind::Inside);
    }
    paint_marker(ui, ink, egui::pos2(rect.left() + 16.0, rect.center().y));
    ui.painter().text(egui::pos2(rect.left() + 32.0, rect.center().y), egui::Align2::LEFT_CENTER, &name, egui::FontId::proportional(12.5), ink.text);
    ui.painter().text(egui::pos2(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, size, egui::FontId::proportional(11.0), ink.muted);
    response.on_hover_text(t("Runs on this computer"))
}

/// A small rounded label: gold for "Downloaded", the accent tint for facts about a model.
fn pill(ui: &mut Ui, ink: Ink, text: &str, marker: bool) {
    let (bg, fg) = if marker { marker_colors(ink) } else { (ink.soft, ink.accent) };
    egui::Frame::new().fill(bg).corner_radius(9.0).inner_margin(egui::Margin::symmetric(7, 1)).show(ui, |ui| {
        ui.label(RichText::new(text).size(10.5).strong().color(fg));
    });
}

/// The download window, while it is open. `model` is the Assistant's model: one the user starts downloading becomes it.
pub(crate) fn show(ctx: &egui::Context, ink: Ink, model: &mut String) {
    let state = shared(ctx);
    if !state.lock().is_ok_and(|st| st.window) {
        return;
    }
    let mut open = true;
    let mut chose: Option<String> = None;
    let mut done = false;
    egui::Window::new(t("Download a local model"))
        .id(egui::Id::unique("sedge.localModels.window"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        // On a small screen the whole window scrolls, so nothing is cut off.
        .max_height(ctx.content_rect().height() - 48.0)
        .vscroll(true)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_width(560.0);
            ui.add(
                egui::Label::new(
                    RichText::new(t(
                        "These run on your computer, so they work offline and nothing you work on leaves it. Each one can read and change your work.",
                    ))
                    .size(12.0)
                    .color(ink.muted),
                )
                .wrap(),
            );
            ui.add_space(8.0);
            let Ok(st) = state.lock() else { return };
            let have: Vec<String> = match &st.installed {
                Some(Ok(models)) => models.iter().map(|m| full(&m.id)).collect(),
                _ => Vec::new(),
            };
            if let Some(Err(e)) = &st.installed {
                ui.add(egui::Label::new(RichText::new(e.clone()).size(12.5).color(ink.text)).wrap());
                ui.add_space(6.0);
            }
            let mut start: Option<String> = None;
            let mut drop_it: Option<String> = None;
            let mut stop_it: Option<String> = None;
            let can = matches!(st.installed, Some(Ok(_)));
            {
                for o in &OFFERS {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(380.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(o.name).size(14.0).strong().color(ink.text));
                                if have.contains(&o.id.to_string()) {
                                    pill(ui, ink, &t("Downloaded"), true);
                                }
                            });
                            ui.add(egui::Label::new(RichText::new(t(o.about)).size(12.0).color(ink.muted)).wrap());
                            ui.horizontal(|ui| {
                                pill(ui, ink, &t("Can edit your work"), false);
                                pill(ui, ink, &fmt(t("{n} GB memory"), &[("n", &o.memory.to_string())]), false);
                            });
                        });
                        ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| match st.downloads.get(o.id) {
                            Some(d) if d.ended.is_none() => {
                                let label = match d.fraction() {
                                    Some(f) => fmt(t("Downloading · {percent}%"), &[("percent", &format!("{:.0}", f * 100.0))]),
                                    None => d.status.clone(),
                                };
                                ui.label(RichText::new(label).size(11.5).color(ink.muted));
                                ui.add(egui::ProgressBar::new(d.fraction().unwrap_or(0.0)).desired_width(150.0).fill(ink.accent));
                                if button(ui, ink, &t("Cancel"), false, true).clicked() {
                                    stop_it = Some(o.id.to_string());
                                }
                            }
                            _ if have.contains(&o.id.to_string()) => {
                                let busy = st.removing.as_deref() == Some(o.id);
                                if button(ui, ink, &if busy { t("Removing…") } else { t("Remove") }, false, !busy).clicked() {
                                    drop_it = Some(o.id.to_string());
                                }
                                ui.label(RichText::new(o.size).size(11.5).color(ink.muted));
                            }
                            other => {
                                if button(ui, ink, &t("Download"), true, can).clicked() {
                                    start = Some(o.id.to_string());
                                }
                                ui.label(RichText::new(fmt(t("About {size}"), &[("size", o.size)])).size(11.5).color(ink.muted));
                                if let Some(Download { ended: Some(Err(e)), .. }) = other {
                                    ui.label(RichText::new(e.clone()).size(11.0).color(ink.muted));
                                }
                            }
                        });
                    });
                }
            }
            ui.separator();
            if let Some(n) = &st.note {
                ui.label(RichText::new(n.clone()).size(11.5).color(ink.muted));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Models are kept by Ollama and shared with your other apps.")).size(11.5).color(ink.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, ink, &t("Done"), true, true).clicked() {
                        done = true;
                    }
                });
            });
            if let Some(id) = stop_it
                && let Some(d) = st.downloads.get(&id)
            {
                d.stop.store(true, Ordering::Relaxed);
            }
            drop(st);
            if let Some(id) = start {
                download(ctx, &id);
                chose = Some(id);
            }
            if let Some(id) = drop_it {
                remove(ctx, &id);
            }
        });
    if (!open || done)
        && let Ok(mut st) = state.lock()
    {
        st.window = false;
    }
    if let Some(id) = chose {
        *model = full(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_call_written_as_text_is_read_as_a_call() {
        let names = ["read_document", "propose_changes"];
        assert!(written_calls(r#"{"name": "read_document", "parameters": {}}"#, &names).is_some());
        assert!(written_calls("```json\n[{\"name\": \"read_document\", \"arguments\": {}}]\n```", &names).is_some());
        // Prose, an unknown tool, and an echoed tool definition are not calls.
        assert!(written_calls("Here is a template for you.", &names).is_none());
        assert!(written_calls(r#"{"name": "delete_everything", "parameters": {}}"#, &names).is_none());
        assert!(
            written_calls(
                r#"[{"type": "function", "function": {"name": "read_document", "parameters": {"type": "object", "properties": {}}}}]"#,
                &names
            )
            .is_none()
        );
    }

    #[test]
    fn changes_written_as_text_are_read_as_a_list() {
        let args = serde_json::json!({"summary": "s", "changes": "[{\"explanation\": \"e\", \"steps\": [{\"command\": \"text.insert\", \"params\": {\"text\": \"[1]\"}}]}]"});
        let fixed = unstring(args);
        assert!(fixed["changes"].is_array());
        // The words to insert stay text, even when they look like a list.
        assert!(fixed["changes"][0]["steps"][0]["params"]["text"].is_string());
    }

    #[test]
    fn python_style_bare_steps_become_one_change() {
        let args = serde_json::json!({"summary": "Add a note", "changes": "[{'action': 'add_note', 'params': {'page': 1, 'text': 'Check'}}]"});
        let fixed = tidy_changes(unstring(args));
        // One change holding the step, explained by the summary.
        assert_eq!(fixed["changes"].as_array().map(Vec::len), Some(1));
        assert!(fixed["changes"][0]["steps"][0]["params"]["text"].is_string());
    }

    #[test]
    fn a_change_missing_pieces_is_filled_in() {
        let args = serde_json::json!({"changes": {"steps": [{"command": "cell.set", "cell": "A1", "input": "Item"}]}});
        let fixed = tidy_changes(args);
        assert!(fixed["summary"].is_string());
        assert!(fixed["changes"][0]["explanation"].is_string());
        // The step's details move under params.
        assert_eq!(fixed["changes"][0]["steps"][0]["params"]["cell"], "A1");
    }

    #[test]
    fn the_tally_sees_failures_parts_and_rejections() {
        let m = |role: &str, content: &str| serde_json::json!({"role": role, "content": content});
        let failing = [m("user", "make a table"), m("assistant", ""), m("tool", "Error: bad")];
        assert!(Tally::of(&failing).failed_tail);
        let going = [m("user", "make a table"), m("assistant", ""), m("tool", "Error: bad"), m("assistant", ""), m("tool", "{\"applied\":true}")];
        let t = Tally::of(&going);
        assert!(!t.failed_tail && t.applied > 0);
        // Only what came after the user's latest message counts.
        let earlier = [m("tool", "Error: old"), m("tool", "Error: old"), m("user", "again")];
        assert!(!Tally::of(&earlier).failed_tail);
    }

    #[test]
    fn a_flat_proposal_becomes_one_change() {
        let args = serde_json::json!({"summary": "Add headers", "steps": [{"command": "cell.set", "params": {"cell": "A1", "input": "Item"}}]});
        let fixed = tidy_changes(args);
        assert_eq!(fixed["changes"].as_array().map(Vec::len), Some(1));
        assert!(fixed["changes"][0]["steps"].is_array() && fixed.get("steps").is_none());
        // And back: the history the model sees uses the flat shape.
        assert!(flatten(fixed)["steps"].is_array());
    }

    #[test]
    fn the_same_proposal_sent_again_is_recognised() {
        let a = serde_json::json!({"summary": "Update the fourth slide's title", "steps": [{"command": "text.set"}]});
        let b = serde_json::json!({"summary": "update the  fourth slide's title", "steps": [{"command": "text.set", "params": {}}]});
        let c = serde_json::json!({"summary": "Update the fifth slide's title", "steps": []});
        assert_eq!(proposal_key(&a), proposal_key(&b));
        assert_ne!(proposal_key(&a), proposal_key(&c));
    }

    #[test]
    fn offers_and_announcements_are_told_apart() {
        assert!(offers_more("Done. Would you like me to continue adding the income section next?"));
        assert!(!offers_more("I added the title and the income table."));
        assert!(announces("I'll create a simple personal budget template for you."));
        assert!(!announces("Shall I add a chart?"));
    }

    #[test]
    fn an_echoed_tool_list_is_not_a_reply() {
        assert!(echoes_tools(r#"[{"type":"function","function":{"name":"list_commands","parameters":{"type":"object","properties":{}}}}]"#));
        assert!(!echoes_tools("Here is your summary."));
    }

    #[test]
    fn a_tagless_name_is_the_latest_tag() {
        assert_eq!(full("llama3.2"), full("llama3.2:latest"));
        assert_ne!(full("qwen3:8b"), full("qwen3:14b"));
    }

    #[test]
    fn offered_models_show_their_friendly_name_and_others_their_own() {
        assert_eq!(display_name("llama3.2"), display_name("llama3.2:latest"));
        assert!(!display_name("llama3.2").contains(':'));
        assert!(display_name("mistral-small3.2").starts_with("mistral"));
    }
}
