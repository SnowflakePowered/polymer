//! Embeds the JavaScript of every crate that declares `deno_core`
//! extensions. `include_js_files!` only records build-time paths, which
//! exist on the build machine alone.
use std::{
    env,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

struct Sources {
    entries: Vec<(String, PathBuf)>,
}

impl Sources {
    const EXTENSIONS: [&str; 4] = ["js", "mjs", "ts", "mts"];
    const SKIPPED: [&str; 6] = [
        "target",
        "tests",
        "testdata",
        "benches",
        "examples",
        "node_modules",
    ];

    fn collect(&mut self, root: &str, directory: &Path) {
        let Ok(entries) = fs::read_dir(directory) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            if path.is_dir() {
                if !Self::SKIPPED.iter().any(|skipped| name == *skipped) {
                    self.collect(root, &path);
                }
                continue;
            }
            if !path
                .extension()
                .is_some_and(|extension| Self::EXTENSIONS.iter().any(|known| extension == *known))
            {
                continue;
            }
            let Ok(relative) = path.strip_prefix(root) else {
                continue;
            };
            let relative = relative.to_string_lossy().replace('\\', "/");
            self.entries.push((format!("{root}/{relative}"), path));
        }
    }
}

fn main() {
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    let output = Command::new(env::var_os("CARGO").expect("cargo sets CARGO"))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--offline",
            "--filter-platform",
        ])
        .arg(env::var("TARGET").expect("cargo sets TARGET"))
        .arg("--manifest-path")
        .arg(Path::new(&manifest).join("Cargo.toml"))
        .output()
        .expect("cargo metadata runs");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("cargo metadata prints JSON");
    let mut sources = Sources {
        entries: Vec::new(),
    };
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let declares_extensions = package["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|dependency| dependency["name"] == "deno_core" && dependency["kind"].is_null());
        let Some(root) = package["manifest_path"]
            .as_str()
            .and_then(|path| Path::new(path).parent())
            .and_then(Path::to_str)
        else {
            continue;
        };
        if declares_extensions {
            if package["source"].is_null() {
                println!("cargo:rerun-if-changed={root}");
            }
            sources.collect(root, Path::new(root));
        }
    }
    sources.entries.sort_by(|left, right| left.0.cmp(&right.0));
    sources.entries.dedup_by(|left, right| left.0 == right.0);
    let mut generated = String::from("static EXTENSION_SOURCES: &[(&str, &str)] = &[\n");
    for (key, path) in &sources.entries {
        println!("cargo:rerun-if-changed={}", path.display());
        let _ = writeln!(
            generated,
            "    ({key:?}, include_str!({:?})),",
            path.display().to_string()
        );
    }
    generated.push_str("];\n");
    let workspace = metadata["workspace_root"].as_str().unwrap_or(&manifest);
    println!("cargo:rerun-if-changed={workspace}/Cargo.lock");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    fs::write(out.join("extension_sources.rs"), generated).expect("OUT_DIR is writable");
}
