//! Tries the questions about pictures on a real model and prints the answers.
//!
//! `cargo run --example look_at_pictures -- <model.gguf> <mmproj.gguf> <folder> [search...]`

use std::path::{Path, PathBuf};
use tidy_lib::{
    llm::server,
    pictures::{plan, vision, worker},
    skills,
};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == worker::FLAG) {
        return worker::serve();
    }
    let [model, eyes, folder, searches @ ..] = &args[..] else {
        eprintln!("usage: look_at_pictures <model.gguf> <mmproj.gguf> <folder> [search...]");
        return;
    };
    let binary = server::find_binary(None).expect("run scripts/fetch-llama-server first");
    let log = std::env::temp_dir().join("look-at-pictures.log");
    let (model, eyes) = (Path::new(model), PathBuf::from(eyes));
    let mut s = server::start(&binary, model, Some(&eyes), 4096, false, &log).unwrap();
    let endpoint = s.endpoint();
    server::wait_ready(&endpoint.url, std::time::Duration::from_secs(120), || {
        s.alive()
    })
    .await
    .unwrap();

    let mut seen = Vec::new();
    for p in plan::list(&skills::scan(Path::new(folder), |_| true).unwrap(), true).pictures {
        let small = match worker::thumb(p.path.clone(), vision::LOOK_PIXELS) {
            Ok(s) => s,
            Err(e) => {
                println!("{}: {e}", p.name);
                continue;
            }
        };
        let look = vision::look(&endpoint, &small).await.unwrap();
        println!("{}: {look:#?}", p.name);
        if let Ok(m) = worker::measure(p.path.clone()) {
            println!("sharpness {:.0}", m.sharpness);
        }
        seen.extend(look.map(|l| (p, l)));
    }
    for (folder, pictures) in plan::by_subject(&seen) {
        let names: Vec<&str> = pictures.iter().map(|p| &*p.name).collect();
        println!("{folder}: {}", names.join(", "));
    }
    for search in searches {
        let mut names = Vec::new();
        for batch in seen.chunks(vision::FIND_BATCH) {
            let looks: Vec<_> = batch.iter().map(|(_, l)| l).collect();
            let hits = vision::find(&endpoint, search, &looks).await.unwrap();
            names.extend(hits.into_iter().map(|i| &*batch[i].0.name));
        }
        println!("find {search:?}: {}", names.join(", "));
        println!(
            "understand: {:?}",
            vision::understand(&endpoint, search).await
        );
    }
}
