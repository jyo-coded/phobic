//! Runs the measuring, the Studio and the import of a ready-made file on a model file, for development. Everything goes
//! to the home given by AGENT_HOME, which needs the engine (`engines`).
//!
//!     cargo run --release -p agentcore --example abl -- test   <model.gguf>
//!     cargo run --release -p agentcore --example abl -- build  <model.gguf>
//!     cargo run --release -p agentcore --example abl -- import <model.gguf> <file.gguf>
//!     cargo run --release -p agentcore --example abl -- fit    <model.gguf> <file.gguf> [out.gguf]      (no engine)

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use agentcore::app::{self, Footprint};
use agentcore::gguf::Gguf;
use agentcore::studio::{self, Progress, Target};
use agentcore::{abliteration, download};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (what, model) = (a[0].as_str(), agentcore::policy::plain(std::fs::canonicalize(&a[1])?)); // the engine runs in another folder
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
