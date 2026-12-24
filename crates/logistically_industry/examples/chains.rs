//! Prints industry chains for design review.
//!
//! ```text
//! cargo run -p logistically_industry --example chains                       # steel_rail and container
//! cargo run -p logistically_industry --example chains -- coke flour         # any commodity keys
//! cargo run -p logistically_industry --example chains -- --year 1880 steel_rail
//! cargo run -p logistically_industry --example chains -- --summary
//! cargo run -p logistically_industry --example chains -- --dir path/to/data --summary
//! ```
//!
//! It also runs the whole-set validation and prints any problems.
use std::{path::PathBuf, process::ExitCode};

use logistically_core::Catalog;
use logistically_industry::{load_default, load_dir, summary, upstream_tree_by_key, validate};

fn main() -> ExitCode {
    let mut keys = Vec::new();
    let mut year = None;
    let mut dir: Option<PathBuf> = None;
    let mut want_summary = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--summary" => want_summary = true,
            "--year" => match args.next().and_then(|y| y.parse().ok()) {
                Some(y) => year = Some(y),
                None => {
                    eprintln!("--year needs a number");
                    return ExitCode::FAILURE;
                }
            },
            "--dir" => match args.next() {
                Some(d) => dir = Some(d.into()),
                None => {
                    eprintln!("--dir needs a path");
                    return ExitCode::FAILURE;
                }
            },
            _ => keys.push(arg),
        }
    }
    if keys.is_empty() && !want_summary {
        keys = vec!["steel_rail".into(), "container".into()];
    }

    let mut catalog = Catalog::new();
    let loaded = match &dir {
        Some(d) => load_dir(d, &mut catalog),
        None => load_default(&mut catalog),
    };
    let data = match loaded {
        Ok(data) => data,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };

    if want_summary {
        println!("{}", summary(&data, &catalog));
    }
    for key in &keys {
        match upstream_tree_by_key(&data, &catalog, key, year) {
            Some(tree) => println!("{tree}"),
            None => eprintln!("no commodity `{key}`"),
        }
    }
    let problems = validate(&data, &catalog);
    if problems.is_empty() {
        println!("Validation: no problems.");
        ExitCode::SUCCESS
    } else {
        for p in &problems {
            println!("problem: {p}");
        }
        ExitCode::FAILURE
    }
}
