//! Testa o detector de nome do equipamento com prompts colados no terminal.
//!
//! PowerShell, na raiz do repositório:
//!     cargo run -p rumvex-core --example detectar_nome
//! Cole um prompt por linha (ex.: `RTR-LAB-01#`) e veja o resultado.
//! Linha vazia ou Ctrl+Z + Enter encerra.

use std::io::{BufRead, Write};

use rumvex_core::prompt::{Detection, classify};

fn main() {
    println!("Cole um prompt por linha (linha vazia encerra):");
    let stdin = std::io::stdin();
    loop {
        print!("> ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        match stdin.lock().read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        match classify(line) {
            Detection::Name(name) => println!("   NOME DETECTADO: {name}"),
            Detection::Generic(name) => {
                println!("   prompt genérico/de fábrica ({name}): não vira description")
            }
            Detection::NotPrompt => println!("   não reconhecido como prompt"),
        }
    }
}
