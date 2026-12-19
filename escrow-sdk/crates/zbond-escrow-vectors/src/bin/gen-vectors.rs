//! `gen-vectors [DIR]` — записать тест-векторы EP-1 (по умолчанию в `escrow-sdk/spec/test-vectors/`).
//! `gen-vectors --check [DIR]` — только сравнить с файлами на диске (код 1 при расхождении).

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let check = args.iter().any(|a| a == "--check");
    let dir = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(zbond_escrow_vectors::default_dir);
    let mut stale = 0;
    for (name, value) in zbond_escrow_vectors::generate_all() {
        let path = dir.join(name);
        let text = zbond_escrow_vectors::render(&value);
        if check {
            let ok = std::fs::read_to_string(&path).is_ok_and(|s| s == text);
            println!(
                "{}: {}",
                path.display(),
                if ok { "up to date" } else { "STALE" }
            );
            if !ok {
                stale += 1;
            }
        } else {
            if let Err(e) =
                std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, &text))
            {
                eprintln!("{}: {e}", path.display());
                return ExitCode::FAILURE;
            }
            println!("wrote {} ({} bytes)", path.display(), text.len());
        }
    }
    if stale > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
