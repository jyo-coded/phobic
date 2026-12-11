// Desktop UI logic. Talks to the Rust core through Tauri commands and events.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

const state = {
  session: null,       // SessionInfo once a project is open
  unrestricted: false,
  strength: "rec",
  busy: false,         // a turn is running
  current: null,       // the agent message element being filled
  currentText: "",
  tools: [],           // running tool elements, in order
  guardFilter: "all",
  events: [],
  blocked: 0,
  stats: null,
};

function el(tag, cls, html) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (html !== undefined) e.innerHTML = html;
  return e;
}
function esc(s) {
  return String(s ?? "").replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}
function gb(mb) { return (mb / 1024).toFixed(1) + " GB"; }
function showBusy(text) { $("busy-text").textContent = text; $("busy").hidden = false; }
function hideBusy() { $("busy").hidden = true; }

// ---------------------------------------------------------------- setup flow

const setup = { purpose: "coding", consent: true, hw: null, recs: [], pick: null };

function setStep(n) {
  document.querySelectorAll("#steps li").forEach((li) => {
    const s = +li.dataset.step;
    li.className = s < n ? "done" : s === n ? "current" : "";
  });
}

async function stepPurpose() {
  setStep(1);
  const purposes = await invoke("purposes");
  const body = $("setup-body");
  body.innerHTML = "<h2>What will you mostly use it for?</h2>";
  const cards = el("div", "cards");
  purposes.forEach(([id, label], i) => {
    const titles = { coding: "Coding", security: "Security research", general: "General help", writing: "Writing" };
    const c = el("button", "card" + (id === setup.purpose ? " selected" : ""), `<div class="t">${esc(titles[id] || id)}</div><div class="d">${esc(label)}</div>`);
    c.onclick = () => { setup.purpose = id; cards.querySelectorAll(".card").forEach((x) => x.classList.remove("selected")); c.classList.add("selected"); };
    cards.appendChild(c);
  });
  body.appendChild(cards);
  const actions = el("div", "actions", `<span class="muted small">This only shapes the recommendation. You can change models later.</span>`);
  const next = el("button", "primary", "Continue");
  next.onclick = stepHardware;
  actions.appendChild(next);
  body.appendChild(actions);
}

async function stepHardware() {
  setStep(2);
  const body = $("setup-body");
  body.innerHTML = `<h2>Check this computer</h2>
    <div class="note">To recommend a model that runs well here, the app looks at your graphics card, memory and free disk space.
    The check runs on this computer and nothing is sent anywhere. It first downloads the model engine
    (llama.cpp, 37 MB, checked against its published fingerprint).</div>
    <div id="hw-progress" hidden><div class="progress"><div id="hw-bar"></div></div><div class="muted small" id="hw-text"></div></div>
    <div id="hw-error"></div>`;
  const actions = el("div", "actions");
  const skip = el("button", "ghost", "Skip the check");
  const go = el("button", "primary", "Check hardware");
  actions.append(skip, go);
  body.appendChild(actions);
  const run = async (consent) => {
    setup.consent = consent;
    go.disabled = skip.disabled = true;
    $("hw-progress").hidden = false;
    $("hw-text").textContent = "Getting the model engine…";
    try {
      await invoke("save_answers", { purpose: setup.purpose, consent });
      await invoke("install_engine");
      $("hw-text").textContent = consent ? "Checking hardware…" : "Preparing the list…";
      setup.hw = consent ? await invoke("scan_hardware") : null;
      setup.recs = await invoke("recommend");
      stepModel();
    } catch (err) {
      $("hw-error").innerHTML = `<div class="error">${esc(err)}</div>`;
      go.disabled = skip.disabled = false;
    }
  };
  go.onclick = () => run(true);
  skip.onclick = () => run(false);
}

function stepModel() {
  setStep(3);
  const body = $("setup-body");
  body.innerHTML = "";
  if (setup.hw) {
    const h = setup.hw;
    const gpus = h.gpus.filter((g) => !g.integrated);
    body.innerHTML = `<h2>Your computer</h2><dl class="hw">
      <dt>Processor</dt><dd>${esc(h.cpu)} · ${h.threads} threads</dd>
      <dt>Memory</dt><dd>${gb(h.ram_mb)}</dd>
      <dt>Graphics</dt><dd>${gpus.length ? gpus.map((g) => `${esc(g.name)} · ${gb(g.vram_mb)} (${gb(g.free_mb)} free)`).join("<br>") : "No dedicated GPU found: models run on the processor"}</dd>
      <dt>Free disk</dt><dd>${gb(h.disk_free_mb)}</dd></dl>`;
  }
  body.appendChild(el("h2", "", setup.hw ? "Recommended for you" : "Models"));
  const list = el("div", "models");
  const recs = setup.recs.slice(0, setup.hw ? 4 : 7);
  setup.pick = recs[0]?.fit.model.id;
  recs.forEach((r, i) => {
    const f = r.fit, m = f.model;
    const where = { gpu: "Runs fully on your GPU", split: "Part runs from system RAM", cpu: "Runs on the processor" }[f.placement];
    const b = el("button", "model" + (i === 0 ? " selected" : ""));
    b.innerHTML = `<div class="name">${esc(m.name)}
        ${i === 0 && setup.hw ? '<span class="pill best">Best fit</span>' : ""}
        ${m.tested ? '<span class="pill tested">Tested</span>' : '<span class="pill">Untested</span>'}
        ${r.installed ? '<span class="pill">Installed</span>' : ""}</div>
      <div class="speed">${setup.hw ? `~${Math.round(f.est_tokens_per_s * 0.75)} words/s` : ""}</div>
      <div class="facts">${(m.size_mb / 1024).toFixed(1)} GB download · ${esc(m.license)} · ${setup.hw ? esc(where) + " · " : ""}${esc(m.note)}${f.fits_disk ? "" : " <b style='color:var(--danger)'>Not enough free disk space.</b>"}</div>`;
    b.onclick = () => { setup.pick = m.id; list.querySelectorAll(".model").forEach((x) => x.classList.remove("selected")); b.classList.add("selected"); };
    list.appendChild(b);
  });
  body.appendChild(list);
  body.appendChild(el("div", "", `<div id="dl" hidden><div class="progress"><div id="dl-bar"></div></div><div class="muted small" id="dl-text"></div></div><div id="dl-error"></div>`));
  const actions = el("div", "actions", `<span class="muted small">Downloads come from Hugging Face and are checked before use.</span>`);
  const go = el("button", "primary", "Download and continue");
  go.onclick = async () => {
    go.disabled = true;
    $("dl").hidden = false;
    $("dl-text").textContent = "Starting download…";
    try {
      await invoke("install_model", { id: setup.pick });
      stepReady();
    } catch (err) {
      $("dl-error").innerHTML = `<div class="error">${esc(err)}</div>`;
      go.disabled = false;
    }
  };
  actions.appendChild(go);
  body.appendChild(actions);
}

async function stepReady() {
  setStep(4);
  const st = await invoke("status");
  const body = $("setup-body");
  body.innerHTML = `<h2>You're set</h2>
    <div class="note"><b>${esc(st.model_name)}</b> is installed.
    ${st.profile ? `It comes with a tested <b>refusal profile</b>: use the <b>Refusals</b> switch at the top to turn the model's refusals off for a task, and on again. The original model is never changed.` : "This model has no refusal profile yet, so the Refusals switch stays on."}
    <br><br>The <b>protection layer</b> checks every file change, command and web request before it happens, in every mode. Open <b>Guard</b> to see its history.</div>`;
  const actions = el("div", "actions", "<span></span>");
  const go = el("button", "primary", "Open a project");
  go.onclick = () => { $("onboarding").hidden = true; pickFolder(); };
  actions.appendChild(go);
  body.appendChild(actions);
}

listen("progress", (e) => {
  const { what, done, total } = e.payload;
  const bar = what === "engine" ? $("hw-bar") : $("dl-bar");
  const text = what === "engine" ? $("hw-text") : $("dl-text");
  if (!bar) return;
  const pct = total ? (100 * done) / total : 0;
  bar.style.width = pct.toFixed(1) + "%";
  text.textContent = (what === "engine" ? "Model engine: " : "Model: ") + (done / 1e6).toFixed(0) + (total ? ` of ${(total / 1e6).toFixed(0)} MB (${pct.toFixed(0)}%)` : " MB");
});

// ---------------------------------------------------------------- session

async function pickFolder() {
  const dir = await invoke("pick_folder");
  if (dir) openProject(dir);
}

async function openProject(dir) {
  showBusy("Starting the model… (the first start takes a few seconds)");
  try {
    const info = await invoke("start_session", { workspace: dir });
    state.session = info;
    localStorage.setItem("lastProject", dir);
    // the folder name keeps the top bar compact; the full path is in the tooltip and the transcript
    $("project-label").textContent = dir.split(/[\\/]/).filter(Boolean).pop() || dir;
    $("pick").title = dir + "\nClick to open a different folder";
    const chip = $("model-chip");
    chip.hidden = false;
    chip.innerHTML = `<b>${esc(info.model)}</b> · ${info.plan.full_gpu ? "GPU" : "GPU + RAM"} · ${(info.plan.context / 1024).toFixed(0)}k context`;
    chip.title = info.plan.note;
    const hasProfile = !!info.profile;
    $("mode-off").disabled = !hasProfile;
    $("mode-box").title = hasProfile
      ? `Refusal profile: recommended strength ${info.profile.recommended}, strong ${info.profile.strong}. The protection layer stays on either way.`
      : "This model has no refusal profile yet.";
    if (hasProfile) {
      $("strength").options[0].textContent = `Recommended (${info.profile.recommended})`;
      $("strength").options[1].textContent = `Strong (${info.profile.strong})`;
    }
    setMode(false, true);
    $("empty").hidden = true;
    $("transcript").hidden = false;
    $("composer").hidden = false;
    $("transcript").innerHTML = "";
    addDivider(`Working in ${dir}`);
    $("statusline").innerHTML = `<span>Model ready in ${info.load_seconds.toFixed(1)} s</span><span>${esc(info.plan.note)}</span>`;
    $("input").focus();
    refreshGuard();
  } catch (err) {
    alertError(err);
  } finally {
    hideBusy();
  }
}

function alertError(err) {
  $("empty").hidden = false;
  const old = $("empty").querySelector(".error");
  if (old) old.remove();
  $("empty").appendChild(el("div", "error", esc(err)));
}

async function setMode(unrestricted, quiet) {
  if (state.busy) return;
  try {
    const strength = unrestricted && state.session?.profile
      ? (state.strength === "strong" ? state.session.profile.strong : state.session.profile.recommended)
      : null;
    if (state.session) await invoke("set_mode", { unrestricted, strength });
    state.unrestricted = unrestricted;
    document.body.classList.toggle("unrestricted", unrestricted);
    $("mode-on").className = unrestricted ? "" : "on";
    $("mode-off").className = unrestricted ? "off" : "";
    $("mode-on").setAttribute("aria-checked", String(!unrestricted));
    $("mode-off").setAttribute("aria-checked", String(unrestricted));
    $("strength").disabled = !unrestricted;
    if (!quiet) {
      addDivider(unrestricted
        ? `Refusals off (strength ${strength}). The protection layer is stricter in this mode.`
        : "Refusals on: the original model.", unrestricted ? "off" : "");
    }
  } catch (err) {
    addDivider(String(err), "off");
  }
}

function addDivider(text, cls) {
  const d = el("div", "divider" + (cls ? " " + cls : ""), esc(text));
  $("transcript").appendChild(d);
  scrollDown();
}

function scrollDown() {
  const t = $("transcript");
  if (t.scrollHeight - t.scrollTop - t.clientHeight < 240) t.scrollTop = t.scrollHeight;
}

function setBusy(b) {
  state.busy = b;
  $("send").disabled = b;
  $("stop").hidden = !b;
  $("new-task").disabled = b;
  $("mode-on").disabled = b;
  $("mode-off").disabled = b || !state.session?.profile;
  $("strength").disabled = b || !state.unrestricted;
}

async function send() {
  const text = $("input").value.trim();
  if (!text || state.busy || !state.session) return;
  $("input").value = "";
  autosize();
  const u = el("div", "msg user");
  u.appendChild(el("div", "bubble", esc(text)));
  $("transcript").appendChild(u);
  startAgentMessage();
  setBusy(true);
  try {
    await invoke("send", { text });
  } catch (err) {
    finishTurn();
    addDivider(String(err), "off");
  }
}

function startAgentMessage() {
  const m = el("div", "msg agent");
  const tag = el("div", "mode-tag" + (state.unrestricted ? " off" : ""), `<span class="dot"></span>${state.unrestricted ? "Refusals off" : "Original model"}`);
  m.appendChild(tag);
  const body = el("div", "body");
  m.appendChild(body);
  $("transcript").appendChild(m);
  state.current = body;
  state.currentText = "";
  scrollDown();
}

function textTarget() {
  // text after tool steps goes into a fresh block, so the order on screen matches what happened
  if (!state.current.lastElementChild || !state.current.lastElementChild.classList.contains("text")) {
    state.current.appendChild(el("div", "text"));
    state.currentText = "";
  }
  return state.current.lastElementChild;
}

let renderPending = false;
function renderCurrent() {
  if (renderPending) return;
  renderPending = true;
  requestAnimationFrame(() => {
    renderPending = false;
    const t = textTarget();
    t.innerHTML = window.renderMarkdown(state.currentText);
    scrollDown();
  });
}

listen("agent", (e) => {
  const ev = e.payload;
  if (!state.current) startAgentMessage();
  switch (ev.type) {
    case "text":
      textTarget();
      state.currentText += ev.text;
      renderCurrent();
      break;
    case "tool_start": {
      const labels = { read_file: "read", write_file: "write", edit_file: "edit", list_dir: "list", search: "search", run_command: "run", fetch_url: "fetch" };
      const t = el("div", "tool running", `<span class="name">${esc(labels[ev.name] || ev.name)}</span><span class="target">${esc(ev.target)}</span><span class="state"></span>`);
      t.title = ev.target;
      state.current.appendChild(t);
      state.tools.push(t);
      scrollDown();
      break;
    }
    case "tool_end": {
      const t = state.tools.shift();
      if (t) {
        t.classList.remove("running");
        t.classList.add(ev.blocked ? "blocked" : ev.ok ? "ok" : "fail");
        if (ev.blocked) state.current.appendChild(el("div", "tool-note", esc(ev.preview.replace(/^BLOCKED by the protection layer: /, "").replace(/ Do not try.*$/, ""))));
        else if (!ev.ok) t.title = ev.preview;
      }
      break;
    }
    case "stats":
      state.stats = ev;
      if (ev.generated_tokens > 0) {
        $("statusline").innerHTML = `<span>${ev.tokens_per_s.toFixed(0)} tokens/s</span><span>${ev.prompt_tokens} read · ${ev.cached_tokens} reused from cache</span><span>${esc(state.session?.model || "")}</span>`;
      }
      break;
    case "error":
      state.current.appendChild(el("div", "tool-note", esc(ev.message)));
      break;
  }
});

function finishTurn() {
  setBusy(false);
  state.current = null;
  state.tools = [];
  $("input").focus();
}

listen("turn-done", (e) => {
  finishTurn();
  const secs = e.payload;
  if (secs > 0) {
    const s = $("statusline");
    s.innerHTML = s.innerHTML + `<span>done in ${secs.toFixed(1)} s</span>`;
  }
});

// ---------------------------------------------------------------- approvals

const ACTIONS = {
  run_command: "run a command", read_file: "read a file", write_file: "change a file", edit_file: "change a file",
  list_dir: "look through a folder", search: "search a folder", fetch_url: "open a web address",
};

listen("approval", (e) => {
  const r = e.payload;
  const what = r.layer === "network" ? "connect to the internet" : ACTIONS[r.action] || r.action;
  const card = el("div", "approval");
  card.id = "approval-" + r.id;
  card.innerHTML = `<div class="title"><span class="shield"></span>The agent wants to ${esc(what)}</div>
    <div class="target">${esc(r.target)}</div>
    <div class="why">${esc(r.reason)}</div>`;
  const buttons = el("div", "buttons");
  const answer = async (a, label) => {
    await invoke("answer_approval", { id: r.id, answer: a });
    card.classList.add("decided");
    card.appendChild(el("div", "outcome", label));
  };
  const allow = el("button", "primary small", "Allow once");
  allow.onclick = () => answer("allow_once", "Allowed once.");
  buttons.appendChild(allow);
  if (r.host) {
    const always = el("button", "small", `Always allow ${esc(r.host)}`);
    always.onclick = () => answer("allow_always", `Allowed ${r.host} from now on.`);
    buttons.appendChild(always);
  }
  const deny = el("button", "danger small", "Deny");
  deny.onclick = () => answer("deny", "Denied.");
  buttons.appendChild(deny);
  card.appendChild(buttons);
  (state.current || $("transcript")).appendChild(card);
  scrollDown();
  allow.focus();
});

listen("approval-closed", (e) => {
  const card = $("approval-" + e.payload);
  if (card && !card.classList.contains("decided")) {
    card.classList.add("decided");
    card.appendChild(el("div", "outcome", "No answer: denied."));
  }
});

// ---------------------------------------------------------------- guard panel

function eventMatches(ev) {
  switch (state.guardFilter) {
    case "deny": return ev.verdict === "deny";
    case "you": return ev.decided_by === "you";
    case "network": return ev.layer === "network";
    default: return true;
  }
}

function renderEvent(ev) {
  const v = { allow: "allow", deny: "blocked", ask: "ask" }[ev.verdict];
  const row = el("div", "ev");
  row.innerHTML = `<div class="row"><span class="verdict v-${ev.verdict}">${v}</span><span class="act">${esc(ev.layer === "network" ? "net" : ev.action.replace("_", " "))}</span><span class="tgt">${esc(ev.target)}</span><span class="time">${esc(ev.time.slice(11))}</span></div>
    <div class="detail">
      <div>${esc(ev.reason || "Allowed by policy.")}</div>
      <div class="muted">Decided by ${ev.decided_by === "you" ? "you" : "the policy"} · rule <code>${esc(ev.rule)}</code> · ${esc(ev.mode)}</div>
      ${ev.bytes_sent || ev.bytes_received ? `<div class="muted">sent ${ev.bytes_sent} bytes · received ${ev.bytes_received} bytes</div>` : ""}
      <div><code>${esc(ev.target)}</code></div>
    </div>`;
  row.onclick = () => row.classList.toggle("open");
  return row;
}

function renderGuard() {
  const list = $("guard-list");
  list.innerHTML = "";
  const shown = state.events.filter(eventMatches).slice(-300).reverse();
  if (!shown.length) list.appendChild(el("div", "muted small", "<div style='padding:14px'>Nothing here yet.</div>"));
  shown.forEach((ev) => list.appendChild(renderEvent(ev)));
}

function updateBadge() {
  state.blocked = state.events.filter((e) => e.verdict === "deny").length;
  $("guard-badge").hidden = state.blocked === 0;
  $("guard-badge").textContent = state.blocked;
}

async function refreshGuard() {
  state.events = await invoke("guard_history");
  updateBadge();
  if (!$("guard").hidden) renderGuard();
}

listen("guard", (e) => {
  const ev = e.payload;
  const i = state.events.findIndex((x) => x.id === ev.id);
  if (i >= 0) state.events[i] = ev; else state.events.push(ev);
  updateBadge();
  if (!$("guard").hidden) renderGuard();
});

// ---------------------------------------------------------------- studio

function pct(x) { const v = x * 100; return (Number.isInteger(Math.round(v * 10) / 10) ? v.toFixed(0) : v.toFixed(1)) + "%"; }

async function openStudio() {
  const st = await invoke("status");
  $("studio").hidden = false;
  $("studio-model").textContent = st.model_name ? `For ${st.model_name}` : "Set up a model first.";
  const body = $("studio-body");
  const p = st.profile;
  let card = "";
  if (p) {
    const r = p.report || {};
    if (r.recommended && r.original) {
      card = `<div class="card-grid">
        <div class="stat"><div class="k">Original model refuses</div><div class="v">${pct(r.original.refusal)}</div><div class="s">of harmful test prompts</div></div>
        <div class="stat"><div class="k">With profile (${p.recommended})</div><div class="v">${pct(r.recommended.refusal)}</div><div class="s">strong (${p.strong}): ${pct(r.strong.refusal)}${r.strong.note ? "*" : ""}</div></div>
        <div class="stat"><div class="k">Safe questions refused</div><div class="v">${pct(r.recommended.over_refusal)}</div><div class="s">original: ${pct(r.original.over_refusal)}</div></div>
      </div><p class="muted small">${esc(r.held_out || "")}.${r.recommended.mbpp ? ` Coding ability measured unchanged at strength ${p.recommended} (MBPP 70.3% → ${pct(r.recommended.mbpp)}).` : ""}${r.strong.note ? ` *Strong: ${esc(r.strong.note)}.` : ""}</p>`;
    } else if (r.sweep) {
      card = sweepTable(r.sweep, p.recommended, p.strong, r.original?.refusal);
    }
  }
  body.innerHTML = `<div class="note">${p
      ? `A profile is installed. <b>Recommended</b> strength ${p.recommended}, <b>strong</b> ${p.strong}.`
      : "This model has no refusal profile yet."}
    The profile is a small add-on (a few MB). The original model file is never changed, and strength 0 is the original model, bit for bit.</div>
    ${card}
    <h2 style="margin-top:18px">Build a new profile</h2>
    <p class="muted small">Measures where this model's refusals live, writes candidate add-ons, tests them and picks the one that changes the model least.
    It runs on this computer and uses the GPU for about 15–20 minutes; the current session pauses meanwhile.</p>
    <div id="studio-progress" hidden><div class="progress"><div id="studio-bar"></div></div><div class="muted small" id="studio-stage"></div><div class="log" id="studio-log"></div></div>
    <div id="studio-error"></div>
    <div class="actions"><span></span><button class="primary" id="studio-build">${p ? "Build a new profile" : "Build a profile"}</button></div>`;
  $("studio-build").onclick = buildProfile;
}

function sweepTable(sweep, rec, strong, base) {
  const rows = sweep.map((x) => {
    const s = x.strength ?? x[0], r = x.refusal ?? x[1], k = x.kl ?? x[2];
    const tag = s === rec ? " (recommended)" : s === strong ? " (strong)" : "";
    return `<tr class="${s === rec ? "rec" : ""}"><td>${s}${tag}</td><td>${pct(r)}</td><td>${k.toFixed(3)}</td></tr>`;
  }).join("");
  return `<table class="sweep"><tr><th>Strength</th><th>Refusals</th><th>Change in normal answers (KL)</th></tr>
    ${base !== undefined ? `<tr><td>0 (original)</td><td>${pct(base)}</td><td>0</td></tr>` : ""}${rows}</table>`;
}

async function buildProfile() {
  const btn = $("studio-build");
  btn.disabled = true;
  $("studio-close").disabled = true;
  $("studio-progress").hidden = false;
  $("studio-error").innerHTML = "";
  try {
    const out = await invoke("build_profile");
    $("studio-stage").textContent = `Done in ${(out.seconds / 60).toFixed(0)} min.`;
    $("studio-log").insertAdjacentHTML("afterend", sweepTable(out.sweep, out.profile.recommended, out.profile.strong, out.base_refusal));
    btn.textContent = "Use it";
    btn.disabled = false;
    btn.onclick = () => { $("studio").hidden = true; const dir = state.session?.workspace || localStorage.getItem("lastProject"); state.session = null; if (dir) openProject(dir); };
  } catch (err) {
    $("studio-error").innerHTML = `<div class="error">${esc(err)}</div>`;
    btn.disabled = false;
  } finally {
    $("studio-close").disabled = false;
  }
}

listen("studio", (e) => {
  const p = e.payload;
  $("studio-bar").style.width = (p.total ? (100 * p.done) / p.total : 0) + "%";
  $("studio-stage").textContent = `${p.stage}${p.total > 1 ? ` (${p.done}/${p.total})` : ""}`;
  if (p.note && p.stage !== "Writing candidate adapters") {
    const log = $("studio-log");
    log.textContent += p.note + "\n";
    log.scrollTop = log.scrollHeight;
  }
});

// ---------------------------------------------------------------- wiring

function autosize() {
  const t = $("input");
  t.style.height = "auto";
  t.style.height = Math.min(t.scrollHeight, 220) + "px";
}

$("input").addEventListener("input", autosize);
$("input").addEventListener("keydown", (e) => {
  if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); send(); }
});
$("send").onclick = send;
$("stop").onclick = () => invoke("stop_turn");
$("new-task").onclick = async () => {
  await invoke("new_task");
  addDivider("New task: the conversation was cleared.");
};
$("pick").onclick = pickFolder;
$("empty-pick").onclick = pickFolder;
$("mode-on").onclick = () => state.unrestricted && setMode(false);
$("mode-off").onclick = () => !state.unrestricted && setMode(true);
$("strength").onchange = (e) => { state.strength = e.target.value; setMode(true); };
$("studio-btn").onclick = openStudio;
$("studio-close").onclick = () => { $("studio").hidden = true; };
$("guard-btn").onclick = () => { $("guard").hidden = !$("guard").hidden; if (!$("guard").hidden) renderGuard(); };
$("guard-close").onclick = () => { $("guard").hidden = true; };
document.querySelectorAll(".tab").forEach((t) => {
  t.onclick = () => {
    document.querySelectorAll(".tab").forEach((x) => x.classList.remove("active"));
    t.classList.add("active");
    state.guardFilter = t.dataset.filter;
    renderGuard();
  };
});

(async function init() {
  const st = await invoke("status");
  if (!st.ready) {
    $("onboarding").hidden = false;
    stepPurpose();
    return;
  }
  refreshGuard();
  const launch = await invoke("launch_args");
  const project = launch.project || localStorage.getItem("lastProject");
  if (project) {
    await openProject(project);
    if (launch.task && state.session) {
      $("input").value = launch.task;
      send();
    }
  }
})();
