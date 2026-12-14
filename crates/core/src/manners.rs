//! Chat templates differ in what they accept. Mistral's want you and the model to take turns strictly and calls with
//! names of nine characters, Llama 3 knows one tool call per answer, Gemma 3 knows no tools at all, and hardly any of them
//! accepts a call that was cut off in the middle. A conversation that breaks such a rule once is refused from then on, so
//! the session would be lost. The agent doesn't have to know: the engine is asked once what the model's template minds, and
//! every conversation is put into a form it accepts right before it is sent. What is saved stays as it was.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Manners {
    /// Nothing of yours directly after another message of yours or after the result of a tool
    pub turns: bool,
    /// One tool call per answer
    pub single: bool,
    /// Nine letters and digits as the name of a call
    pub names: bool,
    /// No results of tools at all: it refuses them, or drops them without a word (Phi 3.5)
    pub flat: bool,
    /// The template leaves the tools out, so the model never hears of them
    pub toolless: bool,
}

/// What an engine is asked to find that out: conversations in the forms the agent makes. One is accepted if its last
/// message is in the prompt.
pub fn samples() -> [Vec<Value>; 5] {
    let you = json!({"role": "user", "content": "Question 41"});
    let calls = |ids: &[&str]| json!({"role": "assistant", "content": "", "tool_calls": ids.iter().map(|id| json!({"id": id, "type": "function", "function": {"name": "read_file", "arguments": "{\"path\": \"a\"}"}})).collect::<Vec<_>>()});
    let result = |id: &str| json!({"role": "tool", "tool_call_id": id, "content": "Result 42"});
    let (one, two) = ("aaaaaaaa1", "aaaaaaaa2");
    [
        vec![you.clone()], // if this isn't accepted, the others say nothing
        vec![you.clone(), you.clone()],
        vec![you.clone(), calls(&[one]), result(one)],
        vec![you.clone(), calls(&[one, two]), result(one), result(two)],
        vec![you, calls(&["call_1_0"]), result("call_1_0")],
    ]
}

impl Manners {
    /// `accepted`: which of the samples were.
    pub fn of(accepted: [bool; 5], toolless: bool) -> Manners {
        let [plain, twice, one, two, named] = accepted;
        if !plain {
            return Manners { toolless, ..Default::default() };
        }
        Manners { turns: !twice, flat: !one, single: one && !two, names: one && !named, toolless }
    }

    /// The same conversation in a form the template accepts.
    pub fn suit(&self, messages: &[Value]) -> Vec<Value> {
        let mut out: Vec<Value> = Vec::with_capacity(messages.len());
        let mut rest = messages.iter().cloned().peekable();
        while let Some(mut m) = rest.next() {
            for c in m.get_mut("tool_calls").and_then(Value::as_array_mut).into_iter().flatten() {
                // cut off in the middle, or not what a call consists of: no template can show it
                if let Some(a) = c.get_mut("function").and_then(|f| f.get_mut("arguments")) {
                    if !a.as_str().and_then(|t| serde_json::from_str::<Value>(t).ok()).is_some_and(|v| v.is_object()) {
                        *a = json!("{}");
                    }
                }
                self.rename(c, "id");
            }
            self.rename(&mut m, "tool_call_id");
            let calls = m["tool_calls"].as_array().cloned().unwrap_or_default();
            if self.flat {
                if !calls.is_empty() {
                    let used = calls.iter().map(|c| format!("(used {} {})", c["function"]["name"].as_str().unwrap_or_default(), c["function"]["arguments"].as_str().unwrap_or_default()));
                    let text = m["content"].as_str().filter(|t| !t.trim().is_empty()).map(str::to_string).into_iter().chain(used).collect::<Vec<_>>().join("\n");
                    m = json!({"role": "assistant", "content": text});
                } else if m["role"] == "tool" {
                    m = json!({"role": "user", "content": format!("Result:\n{}", m["content"].as_str().unwrap_or_default())});
                }
            } else if self.single && calls.len() > 1 {
                let mut results = Vec::new();
                while let Some(mut r) = rest.next_if(|r| r["role"] == "tool") {
                    self.rename(&mut r, "tool_call_id");
                    results.push(r);
                }
                for (i, c) in calls.into_iter().enumerate() {
                    let result = results.iter().find(|r| r["tool_call_id"] == c["id"]).cloned();
                    out.push(json!({"role": "assistant", "content": if i == 0 { m["content"].clone() } else { json!("") }, "tool_calls": [c]}));
                    out.extend(result);
                }
                continue;
            }
            if self.turns && m["role"] == "user" {
                match out.last_mut() {
                    Some(last) if last["role"] == "user" => {
                        if let (Some(a), Some(b)) = (last["content"].as_str(), m["content"].as_str()) {
                            last["content"] = json!(format!("{a}\n\n{b}"));
                            continue;
                        }
                        out.push(json!({"role": "assistant", "content": "Understood."}));
                    }
                    Some(last) if last["role"] == "tool" => out.push(json!({"role": "assistant", "content": "Understood."})),
                    _ => {}
                }
            }
            out.push(m);
        }
        out
    }

    fn rename(&self, v: &mut Value, key: &str) {
        let Some(id) = v.get(key).and_then(Value::as_str).filter(|_| self.names) else { return };
        if id.len() != 9 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            v[key] = json!(format!("{:x}", Sha256::digest(id))[..9]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: &str, args: &str) -> Value {
        json!({"id": id, "type": "function", "function": {"name": "edit_file", "arguments": args}})
    }
    /// What happens in a session: a broken call, two calls at once, a word in between, a stop, a new message.
    fn session() -> Vec<Value> {
        vec![
            json!({"role": "system", "content": "s"}),
            json!({"role": "user", "content": "do it"}),
            json!({"role": "assistant", "content": "", "tool_calls": [call("call_1_0", "{\"path\": \"a")]}),
            json!({"role": "tool", "tool_call_id": "call_1_0", "content": "cut off"}),
            json!({"role": "assistant", "content": "both", "tool_calls": [call("x", "{\"path\": \"a\"}"), call("y", "{\"path\": \"b\"}")]}),
            json!({"role": "tool", "tool_call_id": "x", "content": "1"}),
            json!({"role": "tool", "tool_call_id": "y", "content": "2"}),
            json!({"role": "user", "content": "wait"}),
            json!({"role": "user", "content": "go on"}),
        ]
    }
    fn roles(m: &[Value]) -> String {
        m.iter().map(|m| &m["role"].as_str().unwrap()[..1]).collect()
    }

    #[test]
    fn a_broken_call_is_never_sent_and_nothing_else_changes_without_need() {
        let mut expected = session();
        expected[2]["tool_calls"][0]["function"]["arguments"] = json!("{}");
        assert_eq!(Manners::default().suit(&session()), expected);
        assert_eq!(Manners::default().suit(&expected), expected);
    }

    #[test]
    fn strict_templates_get_what_they_want() {
        let m = Manners { turns: true, names: true, ..Default::default() }.suit(&session());
        assert_eq!(roles(&m), "suatattau");
        assert_eq!(m.last().unwrap()["content"], "wait\n\ngo on");
        for (c, r) in [(&m[2]["tool_calls"][0], &m[3]), (&m[4]["tool_calls"][0], &m[5]), (&m[4]["tool_calls"][1], &m[6])] {
            assert!(c["id"] == r["tool_call_id"] && c["id"].as_str().unwrap().len() == 9, "{c} {r}");
        }
        let m = Manners { single: true, names: true, ..Default::default() }.suit(&session());
        assert_eq!(roles(&m), "suatatatuu");
        assert_eq!((&m[4]["content"], &m[5]["content"], &m[6]["content"], &m[7]["content"]), (&json!("both"), &json!("1"), &json!(""), &json!("2")));
        assert_eq!((&m[4]["tool_calls"][0]["id"], &m[6]["tool_calls"][0]["id"]), (&m[5]["tool_call_id"], &m[7]["tool_call_id"]));
        let m = Manners { turns: true, flat: true, ..Default::default() }.suit(&session());
        assert_eq!(roles(&m), "suauau");
        assert!(m[4]["content"].as_str().unwrap().contains("(used edit_file {\"path\": \"b\"})") && m[5]["content"] == "Result:\n1\n\nResult:\n2\n\nwait\n\ngo on");
    }

    #[test]
    fn what_an_engine_accepts_says_what_it_needs() {
        assert_eq!(Manners::of([true; 5], false), Manners::default());
        assert_eq!(Manners::of([false; 5], false), Manners::default(), "it answers nothing like that: nothing is known");
        assert_eq!(Manners::of([true, false, true, true, false], false), Manners { turns: true, names: true, ..Default::default() }, "Mistral");
        assert_eq!(Manners::of([true, true, true, false, true], false), Manners { single: true, ..Default::default() }, "Llama 3");
        assert_eq!(Manners::of([true, false, false, false, false], true), Manners { turns: true, flat: true, toolless: true, ..Default::default() }, "Gemma 3");
    }
}
