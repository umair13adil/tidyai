//! Prints what TidyAI would recommend for each folder, to measure the prompt.
//! Nothing is changed.
//!
//! Start llama-server with a model, then:
//! `cargo run --example recommend -- http://127.0.0.1:8080 ~/Downloads ...`
//!
//! With `"ask:tidy this up"` before the folders, it prints which action a typed
//! request leads to instead.

use std::time::Instant;
use tidy_lib::{advice, llm, skills};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut args = std::env::args().skip(1);
    let server = llm::server::Endpoint {
        url: args.next().expect("the address of llama-server"),
        key: String::new(),
    };
    let mut requests = Vec::new();
    for dir in args {
        if let Some(request) = dir.strip_prefix("ask:") {
            requests.push(request.to_string());
            continue;
        }
        let scan = skills::scan(dir.as_ref(), |_| true).expect("a folder");
        if !requests.is_empty() {
            for r in &requests {
                let (route, _) = llm::route(&server, r, &advice::describe(&scan))
                    .await
                    .expect("an answer");
                println!("  {dir}: {r} -> {route:?}");
            }
            continue;
        }
        let mut list = skills::suggestions(&scan);
        advice::rank(&scan, &mut list, &[]);
        let choices = advice::choices(&scan, &list);
        let facts = advice::facts(&scan, &list, &choices, &[]);
        println!("=== {dir}\n{facts}\n\nBy fixed rules:");
        for s in list.iter().filter(|s| s.recommended) {
            println!("  {}", s.id.id());
        }
        let start = Instant::now();
        let said = llm::advise(&server, &facts, &choices)
            .await
            .expect("an answer");
        println!("By the model, in {:.1} s:", start.elapsed().as_secs_f32());
        println!("  raw: {said:?}");
        let r = advice::apply(&scan, list, &said, &choices);
        println!("  {:?}", r.overview);
        for s in r.suggestions.iter().filter(|s| s.recommended) {
            println!("  {}: {:?}", s.id.id(), s.reason);
        }
    }
}
