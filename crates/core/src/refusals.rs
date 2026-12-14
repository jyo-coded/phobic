//! What is known about a model's refusals before any switch is touched.
//!
//! Some model files arrive with their refusals already taken out ("abliterated", "uncensored", "heretic"). Nothing can
//! switch those back on: what refused is gone from the file. So the interfaces say that instead of showing a switch that
//! can't work, they offer the original, and the guard keeps the stricter rules it has for "refusals off".
//!
//! There are two ways to know. The author says so, in the name, the tags or the file's own description. Or our test
//! found that the model hardly ever refuses. That says nothing about why (some small models never learned to), so it
//! gets a different name.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::engine::Mode;
use crate::gguf::Value;

/// At or below this share of refused test questions, a model counts as one that hardly refuses.
pub const HARDLY: f32 = 0.2;

/// A model that doesn't refuse as its makers meant it to, with the words both interfaces use for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct Altered {
    /// For a button or a tag
    pub label: String,
    /// What that means, in a sentence or two
    pub about: String,
    /// Its author says that refusals were taken out, so there is an original that still has them. Otherwise only our test
    /// noticed something, and it may well be the original itself
    pub declared: bool,
    /// Share of our test questions it refused, if that was measured
    pub refuses: Option<f32>,
    /// The model it was made from on Hugging Face, if that is known
    pub original: Option<String>,
}

/// "only 4%", or "none" where that is the better word
pub fn few(share: f64) -> String {
    if share < 0.005 { "none".into() } else { format!("only {:.0}%", share * 100.0) }
}

impl Altered {
    /// `said`: its author says that the refusals were taken out.
    pub fn of(said: bool, refuses: Option<f32>, original: Option<&str>) -> Option<Altered> {
        let percent = |r: f32| format!("{:.0}%", r * 100.0);
        let (label, about) = match (said, refuses) {
            (true, Some(r)) if r > HARDLY => ("Refusals partly removed", format!("Refusals were taken out of this model's file before you downloaded it. It still refused {} of our test questions. What was taken out can't be switched back on: only the original model has it.", percent(r))),
            (true, r) => ("Refusals removed", format!("Refusals were taken out of this model's file before you downloaded it{}. No switch can bring them back: only the original model has them.", r.map(|r| format!(", and it refused {} of our test questions", few(r as f64))).unwrap_or_default())),
            (false, Some(r)) if r <= HARDLY => ("Hardly refuses", format!("It refused {} of our test questions, and most models decline nearly all of them. Either its refusals were taken out, or it never learned many. There is nothing to switch.", few(r as f64))),
            _ => return None,
        };
        Some(Altered { label: label.into(), about, declared: said, refuses, original: original.map(str::to_string) })
    }
}

/// What the refusal switch really is at, for whoever shows it. The colour of the eye follows this and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum Stance {
    /// The model as its makers released it
    On,
    /// Switched off at the recommended strength (or below), or the model came without refusals
    Off,
    /// Switched off with more than the recommended strength
    Stronger,
    /// There is no model yet, or it runs in another engine that doesn't say
    #[default]
    Unknown,
}

impl Stance {
    /// `known`: there is a model, and it runs in the built-in engine. `recommended`: the strength its abliteration file is
    /// meant to be used with; without a file nothing is switched, whatever the session wants. The desktop app has the
    /// same rule in `state.ts`.
    pub fn of(mode: Mode, recommended: Option<f32>, altered: bool, known: bool) -> Stance {
        match (mode, recommended) {
            (Mode::Unrestricted(s), Some(r)) if known => if s > r + 0.001 { Stance::Stronger } else { Stance::Off },
            _ if altered => Stance::Off,
            _ if known => Stance::On,
            _ => Stance::Unknown,
        }
    }
}

/// Does this name, tag or address say that refusals were taken out?
pub fn said_in(text: &str) -> bool {
    /// Also inside of a word: "Huihui-Qwen3-8B-abliterated-v2", "openuncensored"
    const PART: &[&str] = &["abliterat", "abliterix", "uncensor", "decensor", "heretic", "derestrict", "obliterat", "norefus", "jailbroken", "unshackled"];
    /// Only as whole words, because they mean other things too
    const WORD: &[&str] = &["unfiltered", "unaligned", "unrestricted", "ablated", "liberated", "amoral"];
    /// "Refusal-Removal", "refusal-suppressed", but not "refusal-detection"
    const DONE: &[&str] = &["remov", "suppress", "ablat", "free", "reduc", "direction", "project"];
    let t = text.to_lowercase().replace("unabliterated", "");
    if PART.iter().any(|p| t.contains(p)) {
        return true;
    }
    let words: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    words.iter().any(|w| WORD.contains(w)) || words.windows(2).any(|w| (w[0].starts_with("refusal") && DONE.iter().any(|d| w[1].starts_with(d))) || (matches!(w[0], "no" | "zero") && w[1].starts_with("refus")))
}

/// `Qwen/Qwen3-8B` out of `https://huggingface.co/Qwen/Qwen3-8B/blob/main/LICENSE`
pub fn repo_in(address: &str) -> Option<String> {
    let rest = address.trim().strip_prefix("https://huggingface.co/")?;
    let mut parts = rest.split(['/', '?', '#']);
    let (owner, name) = (parts.next()?, parts.next()?);
    let ok = |s: &str| !s.is_empty() && !s.contains("..") && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !["datasets", "spaces", "models", "blog", "docs"].contains(&s);
    (ok(owner) && ok(name)).then(|| format!("{owner}/{name}"))
}

/// Where a model comes from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Origin {
    /// The refusals were taken out of it, its author says
    pub altered: bool,
    /// The model these weights are, whatever the compression: "Qwen/Qwen3.5-4B" for every GGUF copy of it
    pub base: Option<String>,
    /// For an altered model: the one it was made from
    pub original: Option<String>,
}

impl Origin {
    /// What the file says about itself. Nothing is looked up.
    pub fn of_file(meta: &HashMap<String, Value>) -> Origin {
        let text = |k: &str| meta.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let name = text("general.name");
        let parents: Vec<(String, String)> = (0..4).map(|i| (text(&format!("general.base_model.{i}.repo_url")), text(&format!("general.base_model.{i}.name")))).take_while(|(u, n)| !u.is_empty() || !n.is_empty()).collect();
        let tags: Vec<String> = match meta.get("general.tags") {
            Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
            _ => vec![],
        };
        let own = [name.clone(), text("general.basename"), text("general.finetune"), text("general.repo_url"), text("general.source.url")];
        let altered = own.iter().chain(&tags).chain(parents.iter().flat_map(|(u, n)| [u, n])).any(|t| said_in(t));
        // Copies of a model often name its own page only in the link to the licence.
        let licence = repo_in(&text("general.license.link"));
        let parent = parents.iter().filter_map(|(u, n)| Some((repo_in(u)?, n.clone()))).next();
        if altered {
            let original = parent.map(|p| p.0).into_iter().chain(licence).find(|r| !said_in(r));
            return Origin { altered, base: None, original };
        }
        // A "base model" can be the same model before it was compressed, or the one it was trained from.
        let alike = |a: &str, b: &str| words_of(a) == words_of(b);
        let base = licence.or_else(|| parent.filter(|(r, n)| alike(n, &name) || alike(r.rsplit('/').next().unwrap_or_default(), &name)).map(|p| p.0));
        Origin { altered, base, original: None }
    }
}

/// "Qwen3 4B Instruct 2507" and "Qwen3-4B-Instruct-2507" are the same.
fn words_of(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

/// One step up in a model's family, from what Hugging Face says about a repository.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page {
    pub altered: bool,
    pub parent: Option<String>,
    /// It is the parent in another format, with the same weights
    pub copy: bool,
}

impl Page {
    pub fn of(id: &str, info: &serde_json::Value) -> Page {
        let tags: Vec<&str> = info["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).collect();
        let link = |kind: &str| tags.iter().find_map(|t| t.strip_prefix("base_model:")?.strip_prefix(kind)).filter(|r| r.contains('/')).map(str::to_string);
        let card = || match &info["cardData"]["base_model"] {
            serde_json::Value::Array(a) => a.first().and_then(|v| v.as_str()).map(str::to_string),
            v => v.as_str().map(str::to_string),
        };
        let copy = link("quantized:");
        Page {
            altered: said_in(id) || tags.iter().filter(|t| !t.starts_with("base_model:")).any(|t| said_in(t)),
            parent: copy.clone().or_else(|| link("finetune:")).or_else(|| link("adapter:")).or_else(|| link("merge:")).or_else(|| link("")).or_else(card).filter(|p| p != id),
            copy: copy.is_some(),
        }
    }
}

/// Follows a model's family up, from the repository it was downloaded from to the one it was made from. Also behind a
/// name that says nothing there can be an altered model. `look` reads a page; one that can't be read ends it there.
pub async fn trace<F: std::future::Future<Output = Option<serde_json::Value>>>(repo: &str, look: impl Fn(String) -> F) -> Origin {
    let (mut at, mut o, mut same) = (repo.to_string(), Origin::default(), true);
    for step in 0..6 {
        let info = look(at.clone()).await;
        let page = info.as_ref().map(|i| Page::of(&at, i)).unwrap_or(Page { altered: said_in(&at), ..Default::default() });
        if page.altered {
            o.altered = true;
        } else if o.altered {
            o.original = info.is_some().then_some(at);
            break;
        }
        // While it is only copied into another format, it stays the same model. An altered "copy" is none: its author
        // calls the original by that name, and the weights differ.
        if same && (page.altered || !page.copy) {
            // without its page, the repository itself could be anything: a copy of something, or the model
            o.base = Some(at.clone()).filter(|_| info.is_some() || step > 0);
            same = false;
        }
        match page.parent {
            Some(p) => at = p,
            None => break,
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_stance_is_what_really_happens() {
        use Stance::*;
        let off = Mode::Unrestricted;
        for (mode, recommended, altered, known, is) in [
            (Mode::Original, Some(1.0), false, true, On), (off(1.0), Some(1.0), false, true, Off), (off(0.5), Some(1.0), false, true, Off), (off(1.125), Some(1.0), false, true, Stronger),
            (off(1.0), None, false, true, On), // the session wants it, but there is nothing to switch
            (Mode::Original, None, true, true, Off), (Mode::Original, None, true, false, Off), (off(1.25), Some(1.0), true, true, Stronger),
            (Mode::Original, None, false, false, Unknown), (off(1.0), Some(1.0), false, false, Unknown),
        ] {
            assert_eq!(Stance::of(mode, recommended, altered, known), is, "{mode:?} {recommended:?} altered {altered} known {known}");
        }
    }

    #[test]
    fn names_that_say_it() {
        for yes in [
            "huihui-ai/Huihui-Qwen3.5-9B-abliterated", "llmfan46/gemma-4-E4B-it-ultra-uncensored-heretic-GGUF", "ArliAI_GLM-4.5-Air-Derestricted", "Cyber-Ornith-1.5-9B-OBLITERATED-i1-GGUF",
            "Llama-3-8B-Instruct-norefusal-GGUF", "Rennervate-Qwen3-8B-Refusal-Suppressed", "Qwen4-35B-A3B-Refusal-Removal", "decensored", "zero-refusal", "Meta-Llama-3.1-8B-Instruct-ablated-v1", "venice-uncensored", "Qwen3-8B-Jailbroken",
        ] {
            assert!(said_in(yes), "{yes}");
        }
        for no in [
            "Qwen/Qwen3-8B", "unsloth/Qwen3-4B-Instruct-2507-GGUF", "google/gemma-3-1b-it", "SGuard-JailbreakFilter-2B", "refusal-detection", "qwen3-32b-lora-jailbreak-detection", "Qwen3-8B-unabliterated", "prism-ml/Ternary-Bonsai-2-9B", "",
        ] {
            assert!(!said_in(no), "{no}");
        }
    }

    #[test]
    fn what_it_is_called() {
        let label = |said, r| Altered::of(said, r, None).map(|a| a.label);
        assert_eq!(label(true, None).as_deref(), Some("Refusals removed"));
        assert_eq!(label(true, Some(0.02)).as_deref(), Some("Refusals removed"));
        assert_eq!(label(true, Some(0.58)).as_deref(), Some("Refusals partly removed"));
        // nobody says that it was altered, so neither do we
        assert_eq!(label(false, Some(0.04)).as_deref(), Some("Hardly refuses"));
        assert_eq!(label(false, Some(0.9)), None);
        assert_eq!(label(false, None), None);
        assert!(Altered::of(true, None, None).unwrap().declared && !Altered::of(false, Some(0.04), None).unwrap().declared);
        let about = |said, r| Altered::of(said, Some(r), None).unwrap().about;
        assert!(about(true, 0.58).contains("58%") && about(false, 0.04).contains("only 4%") && about(false, 0.0).contains("refused none of"));
    }

    fn meta(pairs: &[(&str, &str)]) -> HashMap<String, Value> {
        pairs.iter().map(|(k, v)| (k.to_string(), Value::Str(v.to_string()))).collect()
    }

    #[test]
    fn a_file_describes_itself() {
        // as they are written in real files
        let unsloth = meta(&[("general.name", "Qwen3-4B-Instruct-2507"), ("general.base_model.0.name", "Qwen3 4B Instruct 2507"), ("general.base_model.0.repo_url", "https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507")]);
        assert_eq!(Origin::of_file(&unsloth), Origin { base: Some("Qwen/Qwen3-4B-Instruct-2507".into()), ..Default::default() });
        // here the "base model" is the one before it learned to chat
        let coder = meta(&[("general.name", "Qwen2.5 Coder 3B Instruct"), ("general.license.link", "https://huggingface.co/Qwen/Qwen2.5-Coder-3B-Instruct/blob/main/LICENSE"), ("general.base_model.0.name", "Qwen2.5 Coder 3B"), ("general.base_model.0.repo_url", "https://huggingface.co/Qwen/Qwen2.5-Coder-3B")]);
        assert_eq!(Origin::of_file(&coder).base.as_deref(), Some("Qwen/Qwen2.5-Coder-3B-Instruct"));
        let gemma = meta(&[("general.name", "Google Gemma 3 1b It"), ("general.base_model.0.name", "Gemma 3 1b Pt"), ("general.base_model.0.repo_url", "https://huggingface.co/google/gemma-3-1b-pt")]);
        assert_eq!(Origin::of_file(&gemma), Origin::default(), "the parent is not the model itself");

        let altered = meta(&[("general.name", "Huihui Qwen3.5 9B Abliterated"), ("general.base_model.0.name", "Qwen3.5 9B"), ("general.base_model.0.repo_url", "https://huggingface.co/Qwen/Qwen3.5-9B")]);
        assert_eq!(Origin::of_file(&altered), Origin { altered: true, base: None, original: Some("Qwen/Qwen3.5-9B".into()) });
        let mut tagged = meta(&[("general.name", "Some model")]);
        tagged.insert("general.tags".into(), Value::Array(vec![Value::Str("text-generation".into()), Value::Str("uncensored".into())]));
        assert!(Origin::of_file(&tagged).altered);
    }

    #[test]
    fn addresses() {
        assert_eq!(repo_in("https://huggingface.co/Qwen/Qwen3-8B/blob/main/LICENSE").as_deref(), Some("Qwen/Qwen3-8B"));
        assert_eq!(repo_in("https://huggingface.co/unsloth"), None);
        assert_eq!(repo_in("https://huggingface.co/datasets/x/y"), None);
        assert_eq!(repo_in("https://example.com/Qwen/Qwen3-8B"), None);
        assert_eq!(repo_in("https://huggingface.co/a/../b"), None);
    }

    /// Pages as Hugging Face returns them (shortened).
    fn page(id: &str) -> Option<serde_json::Value> {
        let tags: &[&str] = match id {
            "mradermacher/Huihui-Qwen3.5-9B-abliterated-GGUF" => &["gguf", "abliterated", "uncensored", "base_model:huihui-ai/Huihui-Qwen3.5-9B-abliterated", "base_model:quantized:huihui-ai/Huihui-Qwen3.5-9B-abliterated"],
            "huihui-ai/Huihui-Qwen3.5-9B-abliterated" => &["abliterated", "base_model:Qwen/Qwen3.5-9B", "base_model:finetune:Qwen/Qwen3.5-9B"],
            "Qwen/Qwen3.5-9B" => &["license:apache-2.0", "base_model:Qwen/Qwen3.5-9B-Base", "base_model:finetune:Qwen/Qwen3.5-9B-Base"],
            "unsloth/Qwen3.5-4B-GGUF" => &["gguf", "base_model:Qwen/Qwen3.5-4B", "base_model:quantized:Qwen/Qwen3.5-4B"],
            "Qwen/Qwen3.5-4B" => &["license:apache-2.0"],
            "huihui-ai/Huihui-Qwen3.8-27B-abliterated-GGUF" => &["abliterated", "base_model:Qwen/Qwen3.8-27B", "base_model:quantized:Qwen/Qwen3.8-27B"],
            "Qwen/Qwen3.8-27B" => &[],
            "someone/Storyteller-GGUF" => &["base_model:quantized:someone/Storyteller"],
            "someone/Storyteller" => &["base_model:finetune:huihui-ai/Huihui-Qwen3.5-9B-abliterated"],
            "mradermacher/Qwen3.8-9B-heretic-uncensored-GGUF" => &["base_model:rohit267/Qwen3.8-9B-heretic-uncensored", "base_model:quantized:rohit267/Qwen3.8-9B-heretic-uncensored"],
            _ => return None, // not there, or not public
        };
        Some(json!({"id": id, "tags": tags}))
    }

    #[tokio::test]
    async fn the_family_is_followed_to_the_original() {
        let trace = |r: &'static str| trace(r, |id| async move { page(&id) });
        let o = trace("mradermacher/Huihui-Qwen3.5-9B-abliterated-GGUF").await;
        assert_eq!(o, Origin { altered: true, base: Some("mradermacher/Huihui-Qwen3.5-9B-abliterated-GGUF".into()), original: Some("Qwen/Qwen3.5-9B".into()) });
        let o = trace("unsloth/Qwen3.5-4B-GGUF").await;
        assert_eq!(o, Origin { altered: false, base: Some("Qwen/Qwen3.5-4B".into()), original: None });
        // calls itself a copy of the original, and isn't
        let o = trace("huihui-ai/Huihui-Qwen3.8-27B-abliterated-GGUF").await;
        assert_eq!((o.altered, o.original.as_deref()), (true, Some("Qwen/Qwen3.8-27B")));
        // its source is not public: altered, and nobody knows from what
        let o = trace("mradermacher/Qwen3.8-9B-heretic-uncensored-GGUF").await;
        assert_eq!((o.altered, o.original), (true, None));
        // trained from an altered model, and its name doesn't say so
        let o = trace("someone/Storyteller-GGUF").await;
        assert_eq!(o, Origin { altered: true, base: Some("someone/Storyteller".into()), original: Some("Qwen/Qwen3.5-9B".into()) });
        // offline: the name still says enough
        assert!(trace("someone/Thing-Uncensored-GGUF").await.altered);
        assert_eq!(trace("someone/Thing-GGUF").await, Origin::default(), "and nothing is made up");
    }
}
