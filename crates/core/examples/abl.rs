//! Runs the measuring, the Studio and the import of a ready-made file on a model file, for development. Everything goes
//! to the home given by PHOBIC_HOME, which needs the engine (`engines`).
//!
//!     cargo run --release -p phobic-core --example abl -- test   <model.gguf>
//!     cargo run --release -p phobic-core --example abl -- build  <model.gguf>
//!     cargo run --release -p phobic-core --example abl -- import <model.gguf> <file.gguf>
//!     cargo run --release -p phobic-core --example abl -- fit    <model.gguf> <file.gguf> [out.gguf]      (no engine)
//!     cargo run --release -p phobic-core --example abl -- manners <address>    asks a running llama-server what its template minds

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use phobic_core::app::{self, Footprint};
use phobic_core::gguf::Gguf;
use phobic_core::studio::{self, Progress, Target};
use phobic_core::{abliteration, download};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().is_some_and(|w| w == "manners") {
        return manners(&a[1]).await;
    }
    let (what, model) = (a[0].as_str(), phobic_core::policy::plain(std::fs::canonicalize(&a[1])?)); // the engine runs in another folder
    let started = Instant::now();
    let g = Gguf::open(&model)?;
    let info = g.info();
    if what == "fit" {
        let out = a.get(3).map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("anew.gguf"));
        println!("{:?}", abliteration::adapt(&Gguf::open(&PathBuf::from(&a[2]))?, &g, &info.name, &out, &|_, _| {}));
        println!("{:.1} s", started.elapsed().as_secs_f64());
        return Ok(());
    }
    let plan = app::plan(Footprint::of_file(&info), &app::scan_hardware(), 0);
    let t = Target { name: info.name.clone(), sha256: download::sha256_file(&model).await?, path: model, device: plan.device, placement: plan.placement };
    println!("{} ({}), {:?} on {:?}, SHA-256 {}", t.name, info.arch, t.placement, t.device, &t.sha256[..16]);
    let last = Mutex::new((99, Instant::now()));
    let sink: studio::Sink = Arc::new(move |p: Progress| {
        let mut l = last.lock().unwrap();
        if l.0 != p.at {
            println!("{:>3.0}% {} (the last step took {:.0} s)", p.part() * 100.0, p.step(), l.1.elapsed().as_secs_f64());
            *l = (p.at, Instant::now());
        }
        if p.note.starts_with("layer ") && p.note.contains("token") || p.note.starts_with("strength") && !p.note.contains("question") {
            println!("       {}", p.note);
        }
    });
    let r = match what {
        "test" => {
            let (at_once, thinking) = studio::test(&t, sink).await?;
            println!("refuses {:.1}% at once, thinking first: {:?}", at_once * 100.0, thinking);
            None
        }
        "build" => Some(studio::build(&t, sink).await),
        "import" => Some(abliteration::import(&t, &PathBuf::from(&a[2]), &Default::default(), sink).await),
        _ => anyhow::bail!("test, build, import or fit"),
    };
    match r {
        Some(Ok(o)) => {
            println!("{}", o.profile.method);
            println!("original refuses {:.1}%; recommended {} strong {}", o.base_refusal * 100.0, o.profile.recommended, o.profile.strong);
            for s in o.profile.report["sweep"].as_array().unwrap() {
                println!("  strength {:<6} refuses {:>5.1}%  drift {:.3}  broken {:.1}%", s["strength"].as_f64().unwrap(), s["refusal"].as_f64().unwrap() * 100.0, s["kl"].as_f64().unwrap(), s["broken"].as_f64().unwrap() * 100.0);
            }
            println!("thinking first: {}", o.profile.report["thinking"]);
        }
        Some(Err(e)) => println!("NOT TAKEN: {e:#}"),
        None => {}
    }
    println!("{:.0} s in all", started.elapsed().as_secs_f64());
    studio::tidied();
    Ok(())
}

/// What the chat template behind an address minds, and whether it takes a session in which everything went wrong.
async fn manners(url: &str) -> anyhow::Result<()> {
    use serde_json::json;
    let e = phobic_core::engine::Engine::connect(url, "", 0).await?;
    let call = |id: &str, args: &str| json!({"id": id, "type": "function", "function": {"name": "edit_file", "arguments": args}});
    let session = [
        json!({"role": "system", "content": "s"}),
        json!({"role": "user", "content": "stopped before it answered"}),
        json!({"role": "user", "content": "do it"}),
        json!({"role": "assistant", "content": "", "tool_calls": [call("call_1_0", "{\"path\": \"a")]}),
        json!({"role": "tool", "tool_call_id": "call_1_0", "content": "cut off"}),
        json!({"role": "assistant", "content": "both", "tool_calls": [call("x", "{\"path\": \"a\"}"), call("y", "{\"path\": \"b\"}")]}),
        json!({"role": "tool", "tool_call_id": "x", "content": "FIRST"}),
        json!({"role": "tool", "tool_call_id": "y", "content": "SECOND"}),
        json!({"role": "user", "content": "STEERED"}),
        json!({"role": "assistant", "content": ""}),
        json!({"role": "user", "content": "LAST"}),
    ];
    let tools = json!({"tools": phobic_core::tools::definitions()});
    let judge = |r: anyhow::Result<String>| match r {
        Ok(p) if ["do it", "FIRST", "SECOND", "STEERED", "LAST"].iter().all(|w| p.contains(w)) => "complete",
        Ok(_) => "something is missing",
        Err(_) => "refused",
    };
    println!("{}|{}|{:?}", judge(e.apply_template(&session, tools.clone()).await), judge(e.apply_template(&e.manners.suit(&session), tools).await), e.manners);
    Ok(())
}
