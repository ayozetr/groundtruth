//! Prints one file of an EVO package as JSON, decoded with the schemas of the user's own SDK:
//! for studying the format. Nothing it reads leaves the user's machine.
//!
//! evo_dump <program with schemas> <package.kspkg> <path in package> <message>
//! evo_dump <program with schemas> --list <package.kspkg> <path prefix>
//! evo_dump <program with schemas> --schema <message or name fragment>
//! evo_dump <program with schemas> --materials <package.kspkg> <path prefix>

use anyhow::{Result, bail};
use gt_evo::{kspkg::Reader, schema::Schemas};
use std::path::Path;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [program, file, path, message] if file == "--file" => {
            // A loose file (as some tools leave them), decoded.
            let schemas = Schemas::from_program(Path::new(program))?;
            let bytes = std::fs::read(path)?;
            println!("{}", serde_json::to_string_pretty(&schemas.to_json(message, &bytes)?)?);
        }
        [_, raw, pkg, path] if raw == "--raw" => {
            // A file as stored, decrypted: to stdout.
            let mut r = Reader::open(Path::new(pkg))?;
            std::io::Write::write_all(&mut std::io::stdout(), &r.read(path)?)?;
        }
        [_, list, pkg, prefix] if list == "--list" => {
            let r = Reader::open(Path::new(pkg))?;
            let want = gt_evo::kspkg::normalize(prefix).to_lowercase();
            for e in r.entries().iter().filter(|e| e.path.to_lowercase().starts_with(&want)) {
                println!("{:>12} {}{}", e.size, e.path, if e.is_dir { "\\" } else { "" });
            }
        }
        [program, flag, what] if flag == "--schema" => {
            let schemas = Schemas::from_program(Path::new(program))?;
            let want = what.to_lowercase();
            for m in schemas
                .pool
                .all_messages()
                .filter(|m| m.full_name().to_lowercase().contains(&want))
            {
                println!("message {}", m.full_name());
                for f in m.fields() {
                    let kind = match f.kind() {
                        prost_reflect::Kind::Message(m) => m.full_name().to_string(),
                        prost_reflect::Kind::Enum(e) => {
                            let values: Vec<String> = e.values().map(|v| v.name().to_string()).collect();
                            format!("enum {} {{{}}}", e.full_name(), values.join(", "))
                        }
                        k => format!("{k:?}"),
                    };
                    let list = if f.is_list() { "repeated " } else { "" };
                    println!("  {:>3} {}{}: {}", f.number(), list, f.name(), kind);
                }
            }
        }
        [program, flag, pkg, prefix] if flag == "--materials" => {
            let schemas = Schemas::from_program(Path::new(program))?;
            let mut r = Reader::open(Path::new(pkg))?;
            let want = gt_evo::kspkg::normalize(prefix).to_lowercase();
            let meshes: Vec<String> = r
                .entries()
                .iter()
                .filter(|e| e.path.to_lowercase().starts_with(&want) && e.path.to_lowercase().ends_with(".mesh"))
                .map(|e| e.path.clone())
                .collect();
            for m in meshes {
                let json = schemas.to_json("MeshData", &r.read(&m)?)?;
                let mats: Vec<String> = json["lods"][0]["batches"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| b["material"].as_str().map(str::to_string))
                    .collect();
                println!("{m}\t{}", mats.join(" "));
            }
        }
        [program, pkg, path, message] => {
            let schemas = Schemas::from_program(Path::new(program))?;
            let mut r = Reader::open(Path::new(pkg))?;
            let bytes = r.read(path)?;
            println!("{}", serde_json::to_string_pretty(&schemas.to_json(message, &bytes)?)?);
        }
        _ => bail!(
            "usage: evo_dump <program> <package> <path> <message> | <program> --list|--raw <package> <prefix|path> | <program> --file <path> <message>"
        ),
    }
    Ok(())
}
