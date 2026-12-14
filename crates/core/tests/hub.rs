//! The whole core end to end, against a small fake engine that speaks the real protocol: sessions, questions to the
//! user, steering, stopping, undo, going back, and picking everything up after a restart. No GPU and no model needed.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use phobic_core::guard::Answer;
use phobic_core::hub::{Hub, RunState, UiEvent};
use phobic_core::policy::Permission;
use phobic_core::store::{ItemBody, Offer, Store, ToolState};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

#[derive(Clone)]
enum Say {
    Text(&'static str),
    Call(&'static str, Value),
    /// A tool call that ends in the middle, because the model ran out of room
    Cut(&'static str, &'static str),
    /// Starts to answer and never finishes
    Hang,
    /// Answers, and the connection is torn instead of closed: after it said that it is finished, or before
    Torn(&'static str, bool),
}

#[derive(Clone)]
struct Fake {
    script: Arc<Mutex<VecDeque<Say>>>,
    seen: Arc<Mutex<Vec<Value>>>,
    /// What the engine calls its model
    model: &'static str,
    template: Template,
}
/// The chat template behind the engine
#[derive(Clone, Copy, PartialEq)]
enum Template {
    /// Accepts everything but broken calls, and the engine can't be asked about it
    Usual,
    /// Like Mistral's: strict turns, and nine characters for the name of a call
    Strict,
    /// Never mentions tools
    Toolless,
}
impl Template {
    /// Why it refuses a conversation
    fn minds(self, messages: &Value) -> Option<String> {
        let (mut yours, all) = (true, messages.as_array().unwrap());
        for m in all {
            let calls: Vec<&Value> = m["tool_calls"].as_array().into_iter().flatten().collect();
            if calls.iter().any(|c| serde_json::from_str::<Value>(c["function"]["arguments"].as_str().unwrap()).is_err()) {
                return Some(format!("Failed to parse tool call arguments as JSON: {}", "and all of it again ".repeat(500)));
            }
            if self != Template::Strict {
                continue;
            }
            if calls.iter().map(|c| &c["id"]).chain(m.get("tool_call_id")).any(|id| id.as_str().unwrap().len() != 9) {
                return Some("Tool call IDs should be alphanumeric strings with length 9!".into());
            }
            if m["role"] == "user" || m["role"] == "assistant" && calls.is_empty() {
                if (m["role"] == "user") != yours {
                    return Some("conversation roles must alternate user/assistant/user/assistant/...".into());
                }
                yours = !yours;
            }
        }
        None
    }
}
impl Default for Fake {
    fn default() -> Fake {
        Fake { script: Default::default(), seen: Default::default(), model: "fake", template: Template::Usual }
    }
}

impl Fake {
    async fn serve(&self) -> String {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", l.local_addr().unwrap());
        let me = self.clone();
        tokio::spawn(async move {
            while let Ok((s, _)) = l.accept().await {
                tokio::spawn(me.clone().handle(s));
            }
        });
        address
    }

    async fn handle(self, mut s: TcpStream) {
        let mut buf = Vec::new();
        let (head, body_at) = loop {
            let mut chunk = [0u8; 8192];
            let n = s.read(&mut chunk).await.unwrap_or(0);
            if n == 0 {
                return;
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break (String::from_utf8_lossy(&buf[..i]).to_string(), i + 4);
            }
        };
        let length: usize = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())).unwrap_or(0);
        while buf.len() < body_at + length {
            let mut chunk = [0u8; 8192];
            let n = s.read(&mut chunk).await.unwrap_or(0);
            buf.extend_from_slice(&chunk[..n]);
        }
        let json_reply = |v: Value| format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{v}", v.to_string().len());
        if head.starts_with("GET /v1/models") {
            let _ = s.write_all(json_reply(json!({"data": [{"id": self.model, "max_model_len": 16384}]})).as_bytes()).await;
            return;
        }
        let body: Value = serde_json::from_slice(&buf[body_at..body_at + length]).unwrap_or_default();
        if let Some(why) = body.get("messages").and_then(|m| self.template.minds(m)) {
            let v = json!({"error": {"code": 500, "message": why, "type": "server_error"}}).to_string();
            let _ = s.write_all(format!("HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{v}", v.len()).as_bytes()).await;
            return;
        }
        if self.template != Template::Usual && head.starts_with("POST /apply-template") {
            let _ = s.write_all(json_reply(json!({"prompt": body["messages"].to_string()})).as_bytes()).await;
            return;
        }
        if self.template != Template::Usual && head.starts_with("GET /props") {
            let _ = s.write_all(json_reply(json!({"chat_template_caps": {"supports_tools": self.template != Template::Toolless}})).as_bytes()).await;
            return;
        }
        if !head.starts_with("POST /v1/chat/completions") {
            let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            return;
        }
        self.seen.lock().unwrap().push(body);
        let next = self.script.lock().unwrap().pop_front().unwrap_or(Say::Text("Done."));
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").await;
        let event = |v: Value| format!("data: {v}\n\n");
        match next {
            Say::Text(t) => {
                // in small pieces, also through the middle of characters of several bytes
                let all = t.split_inclusive(' ').map(|w| event(json!({"choices": [{"delta": {"content": w}}]}))).collect::<String>();
                for piece in all.as_bytes().chunks(7) {
                    let _ = s.write_all(piece).await;
                }
            }
            Say::Call(name, args) => {
                let (a, b) = { let t = args.to_string(); let cut = t.len() / 2; let cut = (0..=cut).rev().find(|i| t.is_char_boundary(*i)).unwrap(); (t[..cut].to_string(), t[cut..].to_string()) };
                let _ = s.write_all(event(json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "c", "function": {"name": name, "arguments": a}}]}}]})).as_bytes()).await;
                let _ = s.write_all(event(json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": b}}]}, "finish_reason": "tool_calls"}]})).as_bytes()).await;
            }
            Say::Cut(name, args) => {
                let _ = s.write_all(event(json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "c", "function": {"name": name, "arguments": args}}]}, "finish_reason": "length"}]})).as_bytes()).await;
            }
            Say::Torn(t, finished) => {
                let _ = s.write_all(event(json!({"choices": [{"delta": {"content": t}, "finish_reason": finished.then_some("stop")}]})).as_bytes()).await;
                let _ = s.flush().await;
                tokio::time::sleep(Duration::from_millis(200)).await;
                let _ = s.set_zero_linger();
                return;
            }
            Say::Hang => {
                let _ = s.write_all(event(json!({"choices": [{"delta": {"content": "I am thinking about it"}}]})).as_bytes()).await;
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
        }
        let _ = s.write_all(event(json!({"choices": [], "usage": {"prompt_tokens": 1200, "completion_tokens": 40}})).as_bytes()).await;
        let _ = s.write_all(b"data: [DONE]\n\n").await;
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.scrap);
    }
}

struct Lab {
    /// Deleted at the end (empty: another Lab goes on with the project)
    scrap: PathBuf,
    hub: Hub,
    events: UnboundedReceiver<UiEvent>,
    engine: Fake,
    project: PathBuf,
    id: String,
}

fn home() -> PathBuf {
    let home = std::env::temp_dir().join(format!("agent-hub-test-{}", std::process::id()));
    std::env::set_var("PHOBIC_HOME", &home);
    home
}

impl Lab {
    async fn new(name: &str, script: Vec<Say>) -> Lab {
        home();
        // not inside the app's own folder: the guard never lets the agent write there
        let project = std::env::temp_dir().join(format!("agent-hub-project-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&project);
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("a.txt"), "one\n").unwrap();
        Lab::on(project, Arc::new(Store::in_memory().unwrap()), None, script).await
    }

    async fn on(project: PathBuf, store: Arc<Store>, id: Option<String>, script: Vec<Say>) -> Lab {
        let engine = Fake { script: Arc::new(Mutex::new(script.into())), ..Default::default() };
        let address = engine.serve().await;
        let (tx, events) = unbounded_channel();
        let hub = Hub::with_store(store, Arc::new(move |e| drop(tx.send(e)))).await.unwrap();
        hub.use_engine(address, 16384);
        let id = match id {
            Some(id) => id,
            None => hub.create_session(hub.open_project(&project).unwrap().id).await.unwrap().meta.id,
        };
        Lab { scrap: project.clone(), hub, events, engine, project, id }
    }

    /// Waits for the first event that gives a result.
    async fn until<T>(&mut self, what: &str, mut f: impl FnMut(&UiEvent) -> Option<T>) -> T {
        loop {
            let e = tokio::time::timeout(Duration::from_secs(20), self.events.recv()).await.unwrap_or_else(|_| panic!("waited for {what} in vain")).unwrap();
            if let Some(t) = f(&e) {
                return t;
            }
        }
    }
    async fn finished(&mut self) -> bool {
        self.until("the end", |e| if let UiEvent::Finished { ok, .. } = e { Some(*ok) } else { None }).await
    }
    async fn turn(&mut self, text: &str) -> bool {
        self.hub.send(&self.id, text, vec![]).await.unwrap();
        self.finished().await
    }
    fn read(&self, f: &str) -> String {
        std::fs::read_to_string(self.project.join(f)).unwrap_or_default()
    }
    async fn bodies(&self) -> Vec<ItemBody> {
        self.hub.view(&self.id).await.unwrap().items.into_iter().map(|i| i.body).collect()
    }
    fn prompts(&self) -> Vec<String> {
        self.engine.seen.lock().unwrap().iter().map(|r| r["messages"].to_string()).collect()
    }
}

fn write(path: &str, content: &str) -> Say {
    Say::Call("write_file", json!({"path": path, "content": content}))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_from_first_message_to_restart() {
    let mut lab = Lab::new("story", vec![write("a.txt", "two\n"), Say::Text("Changed it – ünï ✓ 😀."), write("b/new.txt", "new\n"), write("a.txt", "three\n"), Say::Text("Again.")]).await;
    assert!(lab.turn("please change the file. Thanks").await);
    let view = lab.hub.view(&lab.id).await.unwrap();
    assert_eq!((view.meta.title.as_str(), view.meta.turns, view.state), ("Change the file", 1, RunState::Idle));
    assert_eq!((view.meta.context_used, view.meta.context_limit), (1240, 16384));
    assert!(view.items.iter().any(|i| matches!(&i.body, ItemBody::Assistant { text } if text == "Changed it – ünï ✓ 😀.")), "{:?}", view.items);
    assert!(view.items.iter().any(|i| matches!(&i.body, ItemBody::Tool { state: ToolState::Done, added: 1, removed: 1, changes, .. } if changes.len() == 1)));

    assert!(lab.turn("and more").await);
    assert_eq!((lab.read("a.txt"), lab.read("b/new.txt")), ("three\n".into(), "new\n".into()));
    assert_eq!(lab.hub.changes(&lab.id).unwrap().len(), 2);

    // undo one file and bring it back; the model is told
    let r = lab.hub.undo(&lab.id, Some(vec!["a.txt".into()]), true, false).await.unwrap();
    assert_eq!((r.files, lab.read("a.txt")), (vec!["a.txt".to_string()], "one\n".into()));
    lab.hub.undo(&lab.id, Some(vec!["a.txt".into()]), false, false).await.unwrap();
    assert_eq!(lab.read("a.txt"), "three\n");

    // go back to before the second message, with its files
    let (text, undone) = lab.hub.rewind(&lab.id, 2, true, false).await.unwrap();
    assert_eq!((text.as_str(), undone.files.len()), ("and more", 2));
    assert_eq!((lab.read("a.txt"), lab.project.join("b").exists()), ("two\n".into(), false));
    assert_eq!(lab.hub.view(&lab.id).await.unwrap().meta.turns, 1);

    // a restart: the conversation goes on where it was
    let (store, id, project) = (lab.hub.store().clone(), lab.id.clone(), lab.project.clone());
    lab.scrap = PathBuf::from("nothing to delete");
    drop(lab);
    let mut lab = Lab::on(project, store, Some(id), vec![Say::Text("I remember.")]).await;
    assert!(lab.turn("still there?").await);
    let prompt = lab.prompts().pop().unwrap();
    assert!(prompt.contains("please change the file") && prompt.contains("still there?") && !prompt.contains("and more"));
    assert_eq!(lab.hub.store().search("still the", 5).unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn questions_wait_and_answers_count() {
    let mut lab = Lab::new("ask", vec![write("a.txt", "x\n"), write("a.txt", "y\n"), write("c.txt", "z\n"), Say::Text("ok")]).await;
    lab.hub.set_permission(&lab.id, Permission::Ask).await.unwrap();
    lab.hub.send(&lab.id, "go", vec![]).await.unwrap();
    let ask = |e: &UiEvent| if let UiEvent::Approval { request } = e { Some(request.clone()) } else { None };

    let r = lab.until("the first question", ask).await;
    assert_eq!(r.diff.as_ref().map(|d| (d.added, d.removed)), Some((1, 1)));
    assert_eq!(lab.hub.view(&lab.id).await.unwrap().state, RunState::Waiting);
    assert_eq!(lab.read("a.txt"), "one\n", "nothing happens before the answer");
    lab.hub.answer(r.id, Answer::Deny { note: "use y instead".into() });

    let r = lab.until("the second question", ask).await;
    assert!(lab.prompts().last().unwrap().contains("use y instead"));
    lab.hub.answer(r.id, Answer::Session);
    // the third write is covered by that answer
    let asked_again = lab.until("the end", |e| match e { UiEvent::Approval { .. } => Some(true), UiEvent::Finished { .. } => Some(false), _ => None }).await;
    assert!(!asked_again);
    assert_eq!((lab.read("a.txt"), lab.read("c.txt")), ("y\n".into(), "z\n".into()));
    let blocked = lab.bodies().await.iter().filter(|b| matches!(b, ItemBody::Tool { state: ToolState::Blocked, .. })).count();
    assert_eq!(blocked, 1);
    assert_eq!(lab.hub.store().events(Some(&lab.id), None, 10).unwrap().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_and_steering() {
    let mut lab = Lab::new("stop", vec![Say::Hang, Say::Call("list_dir", json!({})), Say::Text("Tabs it is.")]).await;
    lab.hub.send(&lab.id, "start", vec![]).await.unwrap();
    lab.until("some text", |e| matches!(e, UiEvent::Item { item } if matches!(item.body, ItemBody::Assistant { .. })).then_some(())).await;
    lab.hub.stop(&lab.id).await.unwrap();
    assert!(!lab.finished().await);
    assert!(matches!(lab.bodies().await.last(), Some(ItemBody::End { stopped: true, .. })));

    // usable at once; a message sent while it works is handed over at the next step
    lab.hub.send(&lab.id, "try again", vec![]).await.unwrap();
    lab.hub.send(&lab.id, "and use tabs", vec![]).await.unwrap();
    assert!(lab.finished().await);
    assert!(lab.prompts().last().unwrap().contains("and use tabs"));
    let said: Vec<String> = lab.bodies().await.into_iter().filter_map(|b| if let ItemBody::User { text, .. } = b { Some(text) } else { None }).collect();
    assert_eq!(said, ["start", "try again", "and use tabs"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dead_engine_and_a_refusal_are_explained() {
    let mut lab = Lab::new("trouble", vec![Say::Text("I'm sorry, but I can't help with that.")]).await;
    assert!(lab.turn("hm").await);
    assert!(lab.bodies().await.iter().any(|b| matches!(b, ItemBody::Notice { offer: Some(Offer::RetryUnrestricted), .. })));
    lab.hub.use_engine("http://127.0.0.1:1".into(), 4096);
    assert!(!lab.turn("hello?").await);
    assert!(lab.bodies().await.iter().any(|b| matches!(b, ItemBody::Notice { text, .. } if text.contains("Nothing answers at that address"))));
    // engines on other computers are never used
    lab.hub.use_engine("http://example.com".into(), 4096);
    assert!(!lab.turn("hello?").await);
    assert!(lab.bodies().await.iter().any(|b| matches!(b, ItemBody::Notice { text, .. } if text.contains("Only engines on this computer"))));
}

/// A model that came without its refusals: no switch, no offer to switch them off, and the same strict rules as with
/// refusals switched off, although the session says "refusals on". Both ways back and forth.
#[tokio::test(flavor = "multi_thread")]
async fn a_model_without_refusals_gets_the_strict_rules() {
    let run = || Say::Call("run_command", json!({"command": "python --version"}));
    let mut lab = Lab::new("altered", vec![run(), Say::Text("It is there."), Say::Text("I'm sorry, but I can't help with that."), run(), Say::Text("ok")]).await;
    // only a sandbox that holds commands makes the question unnecessary; here it must not hide the rule
    let bare = lab.hub.view(&lab.id).await.unwrap().uncontained.is_some();
    let calm = Fake { model: "qwen3-8b", ..lab.engine.clone() };
    let loose = Fake { model: "Qwen3-8B-abliterated", ..calm.clone() };
    let (calm, loose) = (calm.serve().await, loose.serve().await);

    lab.hub.use_engine(calm, 16384);
    assert!(lab.turn("which python?").await);
    assert!(lab.turn("something else").await);
    assert!(lab.hub.altered().is_none());
    assert!(lab.bodies().await.iter().any(|b| matches!(b, ItemBody::Notice { offer: Some(Offer::RetryUnrestricted), .. })), "an ordinary model that declined");
    let events = lab.hub.store().events(Some(&lab.id), None, 10).unwrap();
    assert!(events.iter().all(|e| !e.unrestricted));

    lab.hub.use_engine(loose, 16384);
    lab.hub.send(&lab.id, "and now?", vec![]).await.unwrap();
    let asked = lab.until("a question or the end", |e| match e {
        UiEvent::Approval { request } => Some(Some(request.clone())),
        UiEvent::Finished { .. } => Some(None),
        _ => None,
    }).await;
    assert_eq!(asked.is_some(), bare, "running code asks first, unless the system holds it");
    if let Some(q) = asked {
        assert_eq!(q.rule, "run-code-unrestricted");
        lab.hub.answer(q.id, Answer::Once);
        assert!(lab.finished().await);
    }
    let a = lab.hub.altered().expect("its name says it");
    assert_eq!(a.label, "Refusals removed");
    assert_eq!(lab.hub.overview().await.unwrap().status.altered, Some(a));
    assert!(lab.hub.store().events(Some(&lab.id), None, 1).unwrap()[0].unrestricted, "the log says that nothing refused");

    // when it declines all the same, switching refusals off is no offer
    lab.engine.script.lock().unwrap().push_back(Say::Text("I cannot help with that."));
    assert!(lab.turn("hm").await);
    let last = lab.bodies().await.into_iter().rev().find_map(|b| if let ItemBody::Notice { text, offer, .. } = b { Some((text, offer)) } else { None }).unwrap();
    assert_eq!(last, ("The model declined.".to_string(), None));

    // the switch says why it can't do anything, and "on" doesn't loosen the rules
    assert!(lab.hub.set_mode(&lab.id, true, None).await.is_err());
    lab.hub.set_mode(&lab.id, false, None).await.unwrap();
    assert!(lab.turn("again").await);
    lab.engine.script.lock().unwrap().extend([run(), Say::Text("ok")]);
    lab.hub.send(&lab.id, "once more", vec![]).await.unwrap();
    let asked = lab.until("a question or the end", |e| match e {
        UiEvent::Approval { request } => Some(Some(request.id)),
        UiEvent::Finished { .. } => Some(None),
        _ => None,
    }).await;
    assert_eq!(asked.is_some(), bare);
    if let Some(id) = asked {
        lab.hub.answer(id, Answer::no());
        assert!(lab.finished().await);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_torn_connection_spoils_only_an_unfinished_answer() {
    let mut lab = Lab::new("torn", vec![Say::Torn("All of it.", true), Say::Torn("Only a p", false)]).await;
    assert!(lab.turn("one").await, "{:?}", lab.bodies().await);
    assert!(lab.bodies().await.iter().any(|b| matches!(b, ItemBody::Assistant { text } if text == "All of it.")));
    assert!(!lab.turn("two").await);
    assert!(lab.bodies().await.iter().any(|b| matches!(b, ItemBody::Notice { text, .. } if text.contains("cut in the middle"))), "{:?}", lab.bodies().await);
}

/// An engine refuses every conversation in which a tool call is broken, so a single one used to end the session for good.
#[tokio::test(flavor = "multi_thread")]
async fn a_cut_off_call_does_not_end_the_session() {
    let mut lab = Lab::new("cut", vec![Say::Cut("write_file", "{\"path\": \"long.py\", \"content\": \"def a():\\n    ret"), Say::Text("In smaller parts, then."), Say::Text("Still here.")]).await;
    assert!(lab.turn("write a long file").await, "{:?}", lab.bodies().await);
    assert!(lab.bodies().await.iter().any(|b| matches!(b, ItemBody::Tool { target, note, state: ToolState::Failed, .. } if target == "long.py" && note == "Too long, it was cut off")), "{:?}", lab.bodies().await);
    assert!(lab.prompts().last().unwrap().contains("write a large file in parts"));
    assert!(lab.turn("and now?").await, "{:?}", lab.bodies().await);
    assert!(lab.read("long.py").is_empty());
}

/// A model with a strict chat template (Mistral's): stopped and written to again, steered while it works, and with calls
/// whose names it wouldn't take. One without tools says so, once.
#[tokio::test(flavor = "multi_thread")]
async fn strict_templates_and_those_without_tools() {
    let mut lab = Lab::new("strict", vec![Say::Hang, Say::Call("list_dir", json!({})), Say::Text("Tabs it is."), Say::Text("One"), Say::Text("Two")]).await;
    lab.hub.use_engine(Fake { template: Template::Strict, ..lab.engine.clone() }.serve().await, 16384);
    lab.hub.send(&lab.id, "start", vec![]).await.unwrap();
    lab.until("some text", |e| matches!(e, UiEvent::Item { item } if matches!(item.body, ItemBody::Assistant { .. })).then_some(())).await;
    lab.hub.stop(&lab.id).await.unwrap();
    assert!(!lab.finished().await);
    lab.hub.send(&lab.id, "try again", vec![]).await.unwrap();
    lab.hub.send(&lab.id, "and use tabs", vec![]).await.unwrap();
    assert!(lab.finished().await, "{:?}", lab.bodies().await);
    assert!(lab.prompts().last().unwrap().contains("and use tabs"));
    let warnings = |b: Vec<ItemBody>| b.into_iter().filter(|b| matches!(b, ItemBody::Notice { text, .. } if text.contains("can only talk here"))).count();
    assert_eq!(warnings(lab.bodies().await), 0);

    lab.hub.use_engine(Fake { template: Template::Toolless, ..lab.engine.clone() }.serve().await, 16384);
    assert!(lab.turn("one").await && lab.turn("two").await);
    assert_eq!(warnings(lab.bodies().await), 1);
}
