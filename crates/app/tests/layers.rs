//! The layers of `doc/architecture.md`: which crate may use which. The compiler refuses what a crate does not list, so the lists themselves are checked here.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const LAYERS: [(&str, &[&str]); 6] = [
    ("domain", &[]),
    ("services", &["domain"]),
    ("infrastructure", &["domain"]),
    ("inbound", &["domain", "services"]),
    ("view", &["domain", "infrastructure"]),
    ("app", &["domain", "services", "infrastructure", "inbound"]),
];

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_owned()
}

/// The crates of this workspace that `manifest` lists, in whatever kind of dependency.
fn own_dependencies(manifest: &toml::Table) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for (key, value) in manifest {
        if let toml::Value::Table(table) = value {
            if key.ends_with("dependencies") {
                found.extend(
                    table
                        .keys()
                        .filter_map(|name| name.strip_prefix("riggy-"))
                        .map(str::to_owned),
                );
            } else {
                found.extend(own_dependencies(table));
            }
        }
    }
    found
}

fn rust_files(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path());
    entries
        .flat_map(|path| {
            if path.is_dir() {
                rust_files(&path)
            } else {
                vec![path]
            }
        })
        .filter(|path| path.extension().is_some_and(|e| e == "rs"))
        .collect()
}

#[test]
fn every_crate_uses_only_what_its_layer_may_use() {
    let folders: BTreeSet<String> = std::fs::read_dir(crates())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(
        folders,
        LAYERS.iter().map(|(layer, _)| layer.to_string()).collect(),
        "a crate without a layer"
    );
    for (layer, allowed) in LAYERS {
        let manifest = std::fs::read_to_string(crates().join(layer).join("Cargo.toml")).unwrap();
        for used in own_dependencies(&manifest.parse().unwrap()) {
            assert!(
                allowed.contains(&used.as_str()),
                "{layer} must not use {used}"
            );
        }
    }
}

#[test]
fn only_the_start_of_a_process_names_adapters() {
    for (layer, start) in [("view", "start.rs"), ("app", "main.rs")] {
        for file in rust_files(&crates().join(layer).join("src")) {
            if !file.ends_with(Path::new("src").join(start)) {
                assert!(
                    !std::fs::read_to_string(&file)
                        .unwrap()
                        .contains("riggy_infrastructure"),
                    "{} names an adapter",
                    file.display()
                );
            }
        }
    }
}
