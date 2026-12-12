import { render } from "solid-js/web";
import { call, inApp } from "./api";
import { App } from "./App";
import { act, app, applyTheme, newSession, openSession, refresh, set } from "./state";
import "./style/base.css";
import "./style/session.css";
import "./style/pages.css";

if (!inApp) document.documentElement.dataset.plain = "";
// the web view's own menu (reload, save as…) belongs to a browser; text fields keep theirs
addEventListener("contextmenu", (e) => !(e.target as HTMLElement).closest("input, textarea, .selectable") && e.preventDefault());

applyTheme();
render(() => <App />, document.getElementById("root")!);

await refresh();
applyTheme();
if (!app.status?.ready) set("page", "setup");
else {
  const args = await act("launch_args");
  const last = localStorage.getItem("last");
  if (args?.project) {
    const p = await act("open_project", { path: args.project });
    if (p) await newSession(p.id);
    if (args.task && app.open) void act("send", { id: app.open.meta.id, text: args.task, files: [] });
  } else if (last && app.sessions.some((s) => s.id === last && !s.archived)) await openSession(last);
}
void call("ready");
