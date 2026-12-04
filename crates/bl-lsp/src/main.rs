mod analysis;
mod backend;
mod diagnostics;
mod occurrences;

use backend::BioLangBackend;
use tower_lsp::{LspService, Server};

#[tokio::main]
async fn main() {
    // Editors start this program and talk to it on stdin. A person running
    // it by hand gets an answer to the two flags everyone tries, instead of a
    // process that waits in silence.
    match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => {
            println!("bl-lsp {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("--help" | "-h") => {
            println!(
                "bl-lsp {}\nThe BioLang language server.\n\nIt speaks the Language Server Protocol on stdin and stdout and is started\nby an editor, not run by hand. Point your editor's BioLang extension at\nthis executable. `bl lsp` starts the same server.",
                env!("CARGO_PKG_VERSION")
            );
            return;
        }
        _ => {}
    }

    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();

    let (service, socket) = LspService::new(BioLangBackend::new);

    Server::new(stdin, stdout, socket).serve(service).await;
}
