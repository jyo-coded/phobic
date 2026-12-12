//! Desktop app: a Tauri window over the same core the CLI uses. No separate server process: the core runs in this
//! process and streams agent and guard events to the web UI.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // no console window in release builds

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use agentcore::agent::{Agent, AgentEvent};
use agentcore::app::{self, Session};
use agentcore::catalog;
use agentcore::guard::{self, Answer, ApprovalRequest, Approver, GuardEvent};
use agentcore::settings::Settings;
use agentcore::Mode;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::oneshot;

#[derive(Default)]
struct AppState {
    session: tokio::sync::Mutex<Option<Session>>,
    agent: Arc<tokio::sync::Mutex<Option<Agent>>>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Answer>>>>,
    turn: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
}

type Res<T> = Result<T, String>;
fn e<E: std::fmt::Display>(err: E) -> String {
    format!("{err:#}")
}

#[derive(Serialize, Clone)]
struct Progress {
    what: String,
    done: u64,
    total: Option<u64>,
}

fn progress(app: &AppHandle, what: &str) -> impl Fn(u64, Option<u64>) + Send + Sync {
    let app = app.clone();
    let what = what.to_string();
    let last = Mutex::new(0u64);
    move |done, total| {
        let mut l = last.lock().unwrap();
        if done >= *l + 1_000_000 || Some(done) == total {
            *l = done;
            let _ = app.emit("progress", Progress { what: what.clone(), done, total });
        }
    }
}

#[tauri::command]
fn status() -> app::Status {
    app::status()
}

#[derive(Serialize, Default)]
struct LaunchArgs {
    project: Option<String>,
    task: Option<String>,
}

/// `agent-desktop.exe [--project <folder>] [--task "<text>"]` (or a bare folder path) opens straight into a project.
#[tauri::command]
fn launch_args() -> LaunchArgs {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = LaunchArgs::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--project" => { out.project = args.get(i + 1).cloned(); i += 1; }
            "--task" => { out.task = args.get(i + 1).cloned(); i += 1; }
            a if !a.starts_with('-') && PathBuf::from(a).is_dir() => out.project = Some(a.to_string()),
            _ => {}
        }
        i += 1;
    }
    out
}

#[tauri::command]
fn purposes() -> Vec<(String, String)> {
    catalog::PURPOSES.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

#[tauri::command]
fn save_answers(purpose: String, consent: bool) -> Res<()> {
    let mut s = Settings::load();
    s.purpose = Some(purpose);
    s.hardware_consent = consent;
    s.save().map_err(e)
}

#[tauri::command]
async fn install_engine(app: AppHandle) -> Res<()> {
    app::install_engine(&progress(&app, "engine")).await.map_err(e)
}

#[tauri::command]
async fn scan_hardware() -> Res<agentcore::hw::Hardware> {
    tokio::task::spawn_blocking(app::scan_hardware).await.map_err(e)
}

#[derive(Serialize)]
struct Recommendation {
    fit: catalog::Fit,
    installed: bool,
}

#[tauri::command]
async fn recommend() -> Res<Vec<Recommendation>> {
    let hw = tokio::task::spawn_blocking(app::scan_hardware).await.map_err(e)?;
    let purpose = Settings::load().purpose.unwrap_or_else(|| "coding".into());
    Ok(catalog::recommend(&hw, &purpose).into_iter().map(|f| Recommendation { installed: app::model_ready(&f.model), fit: f }).collect())
}

#[tauri::command]
async fn install_model(app: AppHandle, id: String) -> Res<()> {
    app::install_model(&id, &progress(&app, "model")).await.map_err(e)
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = oneshot::channel();
    app.dialog().file().pick_folder(move |f| {
        let _ = tx.send(f.and_then(|p| p.into_path().ok()).map(|p| p.display().to_string()));
    });
    rx.await.ok().flatten()
}

#[derive(Serialize)]
struct SessionInfo {
    model: String,
    model_id: String,
    tested: bool,
    plan: app::Plan,
    profile: Option<agentcore::profile::Profile>,
    load_seconds: f64,
    workspace: String,
    proxy_port: u16,
}

fn approver(app: AppHandle, pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Answer>>>>) -> Approver {
    Arc::new(move |req: ApprovalRequest| {
        let (tx, rx) = oneshot::channel();
        pending.lock().unwrap().insert(req.id, tx);
        let _ = app.emit("approval", req.clone());
        let pending = pending.clone();
        let app = app.clone();
        Box::pin(async move {
            let answer = rx.await.unwrap_or(Answer::Deny);
            pending.lock().unwrap().remove(&req.id);
            let _ = app.emit("approval-closed", req.id);
            answer
        })
    })
}

#[tauri::command]
async fn start_session(app: AppHandle, state: State<'_, AppState>, workspace: String) -> Res<SessionInfo> {
    let dir = PathBuf::from(&workspace);
    if !dir.is_dir() {
        return Err(format!("{workspace} is not a folder."));
    }
    if let Some(h) = state.turn.lock().unwrap().take() {
        h.abort();
    }
    *state.agent.lock().await = None;
    let mut slot = state.session.lock().await;
    if slot.is_none() {
        let s = app::start_session(Some(approver(app.clone(), state.pending.clone())), dir.clone()).await.map_err(e)?;
        // forward guard events to the UI as they happen
        let mut rx = s.guard.events.subscribe();
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            while let Ok(ev) = rx.recv().await {
                let _ = handle.emit("guard", ev);
            }
        });
        *slot = Some(s);
    }
    let s = slot.as_ref().unwrap();
    let agent = Agent::new(s.engine.clone(), s.guard.clone(), dir.clone(), s.proxy.env(), Mode::Original);
    *state.agent.lock().await = Some(agent);
    Ok(SessionInfo {
        model: s.model.name.to_string(),
        model_id: s.model.id.to_string(),
        tested: s.model.tested,
        plan: s.plan.clone(),
        profile: s.profile.clone(),
        load_seconds: s.engine.load_seconds,
        workspace: dir.display().to_string(),
        proxy_port: s.proxy.port,
    })
}

#[tauri::command]
async fn set_mode(state: State<'_, AppState>, unrestricted: bool, strength: Option<f32>) -> Res<String> {
    let session = state.session.lock().await;
    let s = session.as_ref().ok_or("No session yet.")?;
    let mode = if unrestricted {
        let p = s.profile.as_ref().ok_or("This model has no refusal profile yet.")?;
        let v = strength.unwrap_or(p.recommended).clamp(0.125, 2.0);
        Mode::Unrestricted((v * 8.0).round() / 8.0)
    } else {
        Mode::Original
    };
    if let Some(a) = state.agent.lock().await.as_mut() {
        a.set_mode(mode);
    }
    Ok(mode.label())
}

#[tauri::command]
async fn send(app: AppHandle, state: State<'_, AppState>, text: String) -> Res<()> {
    let agent = state.agent.clone();
    if agent.lock().await.is_none() {
        return Err("Open a project folder first.".into());
    }
    let handle = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        let mut guard = agent.lock().await;
        let Some(a) = guard.as_mut() else { return };
        let sink_app = handle.clone();
        let sink: agentcore::agent::EventSink = Arc::new(move |ev: AgentEvent| {
            let _ = sink_app.emit("agent", ev);
        });
        let started = std::time::Instant::now();
        let _ = a.run(&text, sink).await;
        let _ = handle.emit("turn-done", started.elapsed().as_secs_f64());
    });
    *state.turn.lock().unwrap() = Some(task); // aborting it drops the engine request, which stops generation
    Ok(())
}

#[tauri::command]
async fn stop_turn(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    // Deny any open question, then let the turn finish its current step (the engine request ends on its own).
    for (_, tx) in state.pending.lock().unwrap().drain() {
        let _ = tx.send(Answer::Deny);
    }
    if let Some(h) = state.turn.lock().unwrap().take() {
        h.abort();
    }
    let _ = app.emit("turn-done", 0.0);
    Ok(())
}

#[tauri::command]
async fn new_task(state: State<'_, AppState>) -> Res<()> {
    if let Some(a) = state.agent.lock().await.as_mut() {
        a.reset();
    }
    Ok(())
}

#[tauri::command]
fn answer_approval(state: State<'_, AppState>, id: u64, answer: String) -> Res<()> {
    let a = match answer.as_str() {
        "allow_once" => Answer::AllowOnce,
        "allow_always" => Answer::AllowAlways,
        _ => Answer::Deny,
    };
    if let Some(tx) = state.pending.lock().unwrap().remove(&id) {
        let _ = tx.send(a);
    }
    Ok(())
}

/// Builds a refusal profile for the current model. Stops the running session first: the GPU holds one model.
#[tauri::command]
async fn build_profile(app: AppHandle, state: State<'_, AppState>) -> Res<agentcore::studio::Outcome> {
    if let Some(h) = state.turn.lock().unwrap().take() {
        h.abort();
    }
    *state.agent.lock().await = None;
    if let Some(s) = state.session.lock().await.take() {
        s.engine.stop();
    }
    let st = app::status();
    let m = st.model.as_deref().and_then(catalog::find).ok_or("Set up a model first.")?;
    let hw = tokio::task::spawn_blocking(app::scan_hardware).await.map_err(e)?;
    let plan = app::plan(app::Footprint::of(m), &hw, 0);
    let handle = app.clone();
    let sink: agentcore::studio::Sink = Arc::new(move |p| {
        let _ = handle.emit("studio", p);
    });
    agentcore::studio::build(&agentcore::engine::model_path(m.file), m.sha256, plan.device, plan.placement, sink).await.map_err(e)
}

#[tauri::command]
async fn guard_history(state: State<'_, AppState>) -> Res<Vec<GuardEvent>> {
    match state.session.lock().await.as_ref() {
        Some(s) => Ok(s.guard.history()),
        None => Ok(guard::read_log(500)),
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            status, launch_args, purposes, save_answers, install_engine, scan_hardware, recommend, install_model, pick_folder,
            start_session, set_mode, build_profile, send, stop_turn, new_task, answer_approval, guard_history
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                // stop the engine with the window: it holds GPU memory
                let app = window.app_handle().clone();
                let state = app.state::<AppState>();
                let taken = match state.session.try_lock() {
                    Ok(mut s) => s.take(),
                    Err(_) => None,
                };
                if let Some(s) = taken {
                    s.engine.stop();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("failed to start the app window");
}
