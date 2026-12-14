//! Every setting there is, described once: for `/settings`, for `phobic settings`, for completion and for the manual.
//! They are the desktop app's own settings, in the same file. A test makes sure that none is missing here.

use phobic_core::settings::Settings;
use anyhow::{bail, Context, Result};
use serde_json::Value;

pub enum Kind {
    Switch,
    /// Value and name
    Choice(&'static [(&'static str, &'static str)]),
    Number(i64, i64),
    /// Changed with another command, which is named here
    Elsewhere(&'static str),
}

pub struct Entry {
    /// What you type
    pub key: &'static str,
    /// Where it is in the file
    path: &'static str,
    pub group: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub kind: Kind,
    /// It only changes something in the desktop app's window
    pub desktop: bool,
}

const fn e(key: &'static str, path: &'static str, group: &'static str, name: &'static str, about: &'static str, kind: Kind) -> Entry {
    Entry { key, path, group, name, about, kind, desktop: false }
}
const fn d(key: &'static str, path: &'static str, name: &'static str, about: &'static str, kind: Kind) -> Entry {
    Entry { key, path, group: "Only in the desktop app", name, about, kind, desktop: true }
}
use Kind::*;

pub static ALL: &[Entry] = &[
    e("permission", "/permission", "Working", "New sessions", "How much PHOBIC may do without asking. Every session can have its own", Choice(&[("auto", "Work freely"), ("ask", "Ask first"), ("plan", "Plan only")])),
    e("verify", "/verify", "Working", "Check before finishing", "Runs the project's own tests after changes, and fixes what fails before it says it is done", Switch),
    e("purpose", "/purpose", "Working", "Mostly used for", "Decides which models are recommended", Choice(&[("coding", "Writing and fixing code"), ("security", "Security research, CTFs, reverse engineering"), ("general", "General questions and everyday tasks"), ("writing", "Writing and documentation")])),
    e("model", "/model", "Computer", "Model", "The one that answers", Elsewhere("/model")),
    e("sleep", "/sleep_minutes", "Computer", "Unload the model when unused", "Frees the GPU for other programs. It loads again while you type", Choice(&[("3", "After 3 minutes"), ("10", "After 10 minutes"), ("30", "After 30 minutes"), ("120", "After 2 hours"), ("0", "Never")])),
    e("context", "/context", "Computer", "Context size", "How much the model can keep in mind. Automatic picks the most that runs well here", Choice(&[("0", "Automatic"), ("8192", "8,192 tokens"), ("12288", "12,288 tokens"), ("16384", "16,384 tokens"), ("32768", "32,768 tokens"), ("65536", "65,536 tokens")])),
    e("hardware", "/hardware_consent", "Computer", "May look at the hardware", "Needed to recommend models that fit. It stays on this computer", Switch),
    e("engine", "/engine_url", "Computer", "Another engine", "Address of Colibri, LM Studio, Ollama or another server on this computer. Empty: the built-in one", Elsewhere("/engine")),
    e("engine-model", "/engine_model", "Computer", "Its model", "Empty: the first it offers", Elsewhere("/engine")),
    e("sandbox", "/sandbox_off", "Protection", "Run commands in the sandbox", "The system holds commands: only the project can change, and only the guard reaches the network", Switch),
    e("hold", "/hold_connections", "Protection", "Hold every connection", "Nothing leaves without your yes, not even to sites that are normally open", Switch),
    e("allowed", "/allowed_hosts", "Protection", "Sites always allowed", "Your own rules, on top of the built-in ones", Elsewhere("/proxy allow <site>")),
    e("blocked", "/blocked_hosts", "Protection", "Sites always blocked", "Your own rules, on top of the built-in ones", Elsewhere("/proxy block <site>")),
    e("eye", "/effects/eye", "Eye and look", "Show the eye", "PHOBIC's companion. It shows what is really going on, and protects nothing", Switch),
    e("eye-size", "/effects/width", "Eye and look", "Size of the eye", "140 to 440, as in the desktop app: 30 to 52 columns here", Number(140, 440)),
    e("fine-eye", "/effects/picture", "Eye and look", "Finely drawn eye", "A picture made of tiny letters, in terminals that can show one (Windows Terminal). Off: made of text", Switch),
    e("blink", "/effects/idle", "Eye and look", "A life of its own", "It blinks, looks at what you type, then at you, and dozes off", Switch),
    e("scan", "/effects/scan", "Eye and look", "Reads your request", "It goes through your words when they arrive", Switch),
    e("track", "/effects/track", "Eye and look", "Follows the work", "It follows the answer and the running step", Switch),
    e("rise", "/effects/rise", "Eye and look", "Rising characters", "What it is made of moves from bottom to top while the model writes", Switch),
    e("readout", "/effects/gauge", "Eye and look", "Readout", "Figures beside the eye: where it looks, and what the model really sends", Switch),
    e("colours", "/effects/theme", "Eye and look", "Theme colours", "Off: the colours your terminal has", Switch),
    e("theme", "/effects/scheme", "Eye and look", "Theme", "One of 28, by HANCORE", Elsewhere("/theme")),
    e("status-line", "/effects/line", "Eye and look", "Status line", "The mode, the place and the last step as a command", Switch),
    e("reveal", "/effects/reveal", "Eye and look", "Words settle in", "New words appear out of loose characters", Switch),
    e("vanish", "/effects/replay", "Eye and look", "Words vanish when read again", "With /read the words go as the eye passes, and come back", Switch),
    e("zap", "/effects/zap", "Eye and look", "Passing band", "Loose characters sweep through when a session opens", Switch),
    e("low-motion", "/effects/calm", "Eye and look", "Low motion", "Poses instead of movements", Switch),
    d("package", "/effects/on", "Eye and terminal look", "Whether the window uses the optional package", Switch),
    d("appearance", "/theme", "Appearance", "Light or dark window", Choice(&[("system", "As Windows"), ("light", "Light"), ("dark", "Dark")])),
    d("pointer", "/effects/pointer", "Line to your pointer", "A terminal doesn't say where the mouse is. Here the eye follows the cursor", Switch),
    d("field", "/effects/field", "Characters in the message box", "They light up around the mouse", Switch),
    d("eye-place", "/effects/place", "Place of the eye", "Drag it in the window", Elsewhere("the desktop app")),
];

pub fn find(key: &str) -> Option<&'static Entry> {
    let key = key.trim().to_lowercase().replace(['_', ' '], "-");
    ALL.iter().find(|e| e.key == key)
}

/// The same as switch, but the file says the opposite
fn turned(e: &Entry) -> bool {
    e.path == "/sandbox_off"
}

pub fn get(s: &Settings, e: &Entry) -> String {
    let v = serde_json::to_value(s).unwrap_or_default();
    match v.pointer(e.path) {
        Some(Value::Bool(b)) => if *b != turned(e) { "on" } else { "off" }.into(),
        Some(Value::String(t)) => t.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}

/// The value in words.
pub fn shown(s: &Settings, e: &Entry) -> String {
    let v = get(s, e);
    match &e.kind {
        Choice(list) => list.iter().find(|(k, _)| *k == v).map(|(_, n)| n.to_string()).unwrap_or(if v.is_empty() { "not chosen".into() } else { v }),
        Elsewhere(_) if v.is_empty() => match e.key { "engine" => "built in".into(), "theme" => "automatic".into(), "eye-place" => "automatic".into(), _ => "none".into() },
        _ => v,
    }
}

/// What has to happen after a change
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct After {
    /// The engine starts with other values next time
    pub engine: bool,
    /// Sessions decide again how commands are held
    pub sandbox: bool,
}

/// Reads the settings anew, changes one, and saves them: the desktop app may have changed others meanwhile.
pub fn set(e: &Entry, value: &str) -> Result<(Settings, After)> {
    let before = Settings::load();
    let after = changed(&before, e, value)?;
    after.save()?;
    Ok((after, After { engine: matches!(e.path, "/context" | "/engine_url" | "/engine_model"), sandbox: e.path == "/sandbox_off" }))
}

fn changed(s: &Settings, e: &Entry, value: &str) -> Result<Settings> {
    let value = value.trim();
    let mut all = serde_json::to_value(s)?;
    let slot = all.pointer_mut(e.path).context("unknown setting")?;
    *slot = match &e.kind {
        Switch => {
            let on = match value.to_lowercase().as_str() {
                "on" | "true" | "yes" | "1" => true,
                "off" | "false" | "no" | "0" => false,
                "toggle" | "" => (slot == &Value::Bool(true)) == turned(e),
                _ => bail!("`{}` can be on or off.", e.key),
            };
            Value::Bool(on != turned(e))
        }
        Choice(list) => {
            let low = value.to_lowercase();
            let (v, _) = list.iter().find(|(k, n)| *k == low || n.to_lowercase() == low).with_context(|| format!("`{}` can be: {}", e.key, list.iter().map(|(k, n)| format!("{k} ({n})")).collect::<Vec<_>>().join(", ")))?;
            if slot.is_number() { Value::from(v.parse::<i64>()?) } else { Value::from(*v) }
        }
        Number(from, to) => Value::from(value.parse::<i64>().ok().filter(|n| (from..=to).contains(&n)).with_context(|| format!("`{}` is a number from {from} to {to}.", e.key))?),
        Elsewhere(how) => bail!("Change that with {how}."),
    };
    serde_json::from_value(all).context("that value is not possible")
}

/// The next value, for changing it with a key.
pub fn next(s: &Settings, e: &Entry, back: bool) -> Option<String> {
    let now = get(s, e);
    match &e.kind {
        Switch => Some(if now == "on" { "off" } else { "on" }.into()),
        Choice(list) => {
            let i = list.iter().position(|(k, _)| *k == now).unwrap_or(0);
            Some(list[(i + if back { list.len() - 1 } else { 1 }) % list.len()].0.into())
        }
        Number(from, to) => Some((now.parse::<i64>().unwrap_or(*from) + if back { -20 } else { 20 }).clamp(*from, *to).to_string()),
        _ => None,
    }
}

/// A site as you may type it, as the guard wants it
pub fn site(text: &str) -> Result<String> {
    let t = text.trim().to_lowercase();
    let t = t.strip_prefix("https://").or_else(|| t.strip_prefix("http://")).unwrap_or(&t);
    let t = t.split(['/', '?', '#']).next().unwrap_or_default().to_string();
    let name = t.strip_prefix("*.").unwrap_or(&t);
    let ok = name.contains('.') && name.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    if !ok {
        bail!("`{text}` is not a site. Example: example.com");
    }
    Ok(t)
}

pub enum Rule {
    Allow,
    Block,
    Forget,
}
/// Your own rule for a site.
pub fn set_site(name: &str, rule: Rule) -> Result<(Settings, String)> {
    let host = site(name)?;
    let mut s = Settings::load();
    let known = s.allowed_hosts.contains(&host) || s.blocked_hosts.contains(&host);
    s.allowed_hosts.retain(|h| *h != host);
    s.blocked_hosts.retain(|h| *h != host);
    let said = match rule {
        Rule::Allow => {
            s.allowed_hosts.push(host.clone());
            format!("{host} is always allowed.")
        }
        Rule::Block => {
            s.blocked_hosts.push(host.clone());
            format!("{host} is always blocked.")
        }
        Rule::Forget if known => format!("No rule of yours for {host} any more."),
        Rule::Forget => bail!("There is no rule of yours for {host}."),
    };
    s.save()?;
    Ok((s, said))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_setting_of_the_desktop_is_missing() {
        let v = serde_json::to_value(Settings::default()).unwrap();
        let mut paths: Vec<String> = v.as_object().unwrap().keys().filter(|k| *k != "effects").map(|k| format!("/{k}")).collect();
        paths.extend(v["effects"].as_object().unwrap().keys().map(|k| format!("/effects/{k}")));
        for p in &paths {
            assert!(ALL.iter().any(|e| e.path == p), "{p} has no entry");
        }
        assert_eq!(paths.len(), ALL.len(), "one entry for each");
        let purposes: Vec<_> = phobic_core::catalog::PURPOSES.iter().map(|p| p.0).collect();
        let Choice(list) = &find("purpose").unwrap().kind else { panic!() };
        assert_eq!(list.iter().map(|p| p.0).collect::<Vec<_>>(), purposes);
    }

    #[test]
    fn values_go_in_and_come_out() {
        let s = Settings::default();
        let put = |k: &str, v: &str| changed(&s, find(k).unwrap(), v);
        assert!(!put("verify", "off").unwrap().verify);
        assert_eq!(put("context", "16384").unwrap().context, 16384);
        assert_eq!(put("permission", "plan only").unwrap().permission, phobic_core::policy::Permission::Plan);
        assert_eq!(put("eye-size", "300").unwrap().effects.width, 300);
        assert!(put("eye-size", "9").is_err() && put("context", "7").is_err() && put("verify", "maybe").is_err() && put("model", "x").is_err());
        // the file says "off", you say "on"
        assert_eq!(get(&s, find("sandbox").unwrap()), "on");
        let off = put("sandbox", "off").unwrap();
        assert!(off.sandbox_off && get(&off, find("sandbox").unwrap()) == "off");
        assert!(put("sandbox", "toggle").unwrap().sandbox_off);
        assert!(!changed(&off, find("sandbox").unwrap(), "toggle").unwrap().sandbox_off);
        for e in ALL {
            if let Some(v) = next(&s, e, false) {
                let after = changed(&s, e, &v).unwrap();
                assert_eq!(get(&after, e), v, "{}", e.key);
            }
        }
    }

    #[test]
    fn sites() {
        assert_eq!(site("https://Example.com/a?b").unwrap(), "example.com");
        assert_eq!(site("*.example.com").unwrap(), "*.example.com");
        assert!(site("example").is_err() && site("a b.com").is_err() && site("..com").is_err());
    }
}
