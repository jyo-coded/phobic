import { render } from "solid-js/web";
import { call, inApp, on, type Launch } from "./api";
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

async function open(a: Launch | undefined): Promise<boolean> {
  if (!a?.project) return false;
  const p = await act("open_project", { path: a.project });
  if (p) await newSession(p.id);
  if (p && a.task && app.open) void act("send", { id: app.open.meta.id, text: a.task, files: [] });
  return !!p;
}
on("launch", (a) => void open(a)); // the app was started a second time with a folder

await refresh();
applyTheme();
if (!app.status?.ready) set("page", "setup");
else {
  const last = localStorage.getItem("last");
  if (!(await open(await act("launch_args"))) && last && app.sessions.some((s) => s.id === last && !s.archived)) await openSession(last);
}
void call("ready");
