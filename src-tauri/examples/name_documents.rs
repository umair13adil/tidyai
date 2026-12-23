//! Prints the name TidyAI would give each document, to measure accuracy.
//!
//! Start llama-server with a model, then:
//! `cargo run --example name_documents -- http://127.0.0.1:8080 file.pdf ...`

use tidy_lib::{content, llm, naming};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut args = std::env::args().skip(1);
    let first = args.next().expect("the address of llama-server");
    if first == content::FLAG {
        content::print_document(args.next().unwrap().as_ref());
        return;
    }
    let server = llm::server::Endpoint {
        url: first,
        key: String::new(),
    };
    for file in args {
        let Some(text) = content::read(file.as_ref()) else {
            println!("{file}\t(no text)");
            continue;
        };
        let form = llm::fill_form(&server, &text).await.expect("an answer");
        let name = naming::verify(&form, &text)
            .map(|f| naming::file_name(&f, naming::Style::default(), "pdf"));
        println!(
            "{file}\t{}\t{form:?}",
            name.as_deref().unwrap_or("(unknown)")
        );
    }
}
