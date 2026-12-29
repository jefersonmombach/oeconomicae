use std::collections::{HashMap, HashSet};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    L0 = 0,
    L1 = 1,
    L2 = 2,
    L3 = 3,
    L4 = 4,
    L5 = 5,
    L6 = 6,
    App = 7,
}

/// Authoritative layer registry for every workspace crate (excluding `xtask`).
pub fn crate_layer(name: &str) -> Option<Layer> {
    match name {
        // L0: foundation & standalone format parsers
        "oeconomicae-money" | "oeconomicae-time" | "oeconomicae-ofx" | "oeconomicae-csv" => {
            Some(Layer::L0)
        }
        // L1: document model
        "oeconomicae-model" => Some(Layer::L1),
        // L2: operations & algorithms
        "oeconomicae-ops"
        | "oeconomicae-analytics"
        | "oeconomicae-forecast"
        | "oeconomicae-reconcile"
        | "oeconomicae-autocat"
        | "oeconomicae-triggers" => Some(Layer::L2),
        // L3: formats & view preparation
        "oeconomicae-format" | "oeconomicae-viewmodels" | "oeconomicae-charting" => Some(Layer::L3),
        // L4: I/O & external boundaries (Supabase, SQLite, importers, exporters)
        "oeconomicae-storage" | "oeconomicae-importers" | "oeconomicae-exporters" => {
            Some(Layer::L4)
        }
        // L5: core engine
        "oeconomicae-engine" => Some(Layer::L5),
        // L6: UI, automation, testkit
        "oeconomicae-ui-egui" | "oeconomicae-automation" | "oeconomicae-testkit" => Some(Layer::L6),
        // App binaries: allowed to depend on L6 shells & engine
        "oeconomicae" | "oeconomicae-cli" | "oeconomicae-web" | "oeconomicae-web-boot" => {
            Some(Layer::App)
        }
        _ => None,
    }
}

const STANDALONE_L0: &[&str] = &["oeconomicae-ofx", "oeconomicae-csv"];
const FORBIDDEN_BELOW_L6: &[&str] = &["egui", "eframe", "winit", "rfd"];

/// Crates the screens use only through the engine, which re-exports what they need. Their tests
/// and examples (dev-dependencies) may use them directly.
const FORBIDDEN_IN_UI: &[&str] = &["oeconomicae-storage"];
const UI_CRATE: &str = "oeconomicae-ui-egui";

/// A dependency of a workspace crate, as its `Cargo.toml` declares it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Dependency {
    name: String,
    /// Used only by tests and examples.
    dev: bool,
}

pub fn check_layers() -> Result<(), String> {
    let output = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .output()
        .map_err(|e| format!("failed to run cargo metadata: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let json = String::from_utf8(output.stdout)
        .map_err(|e| format!("cargo metadata stdout was not valid UTF-8: {e}"))?;

    let packages = parse_workspace_packages(&json)?;
    let errors = violations(&packages);
    if errors.is_empty() {
        println!("layers: OK ({} workspace crates checked)", packages.len());
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// What in `packages` (each crate's dependencies) breaks the layers.
fn violations(packages: &HashMap<String, Vec<Dependency>>) -> Vec<String> {
    let workspace_names: HashSet<String> = packages.keys().cloned().collect();

    let mut errors = Vec::new();

    for (pkg, deps) in packages {
        if pkg == "xtask" {
            continue;
        }
        let Some(pkg_layer) = crate_layer(pkg) else {
            errors.push(format!(
                "crate `{pkg}` is not registered in xtask/src/layers.rs"
            ));
            continue;
        };

        for Dependency { name: dep, dev } in deps {
            if pkg == UI_CRATE && !dev && FORBIDDEN_IN_UI.contains(&dep.as_str()) {
                errors.push(format!(
                    "layer violation: `{pkg}` may use `{dep}` only through the engine"
                ));
            }

            if pkg_layer < Layer::L6 && FORBIDDEN_BELOW_L6.contains(&dep.as_str()) {
                errors.push(format!(
                    "layer violation: `{pkg}` ({pkg_layer:?}) may not depend on UI crate `{dep}`"
                ));
            }

            if workspace_names.contains(dep) {
                if STANDALONE_L0.contains(&pkg.as_str()) {
                    errors.push(format!(
                        "standalone parser `{pkg}` may not depend on workspace crate `{dep}`"
                    ));
                    continue;
                }
                let Some(dep_layer) = crate_layer(dep) else {
                    errors.push(format!(
                        "dependency `{dep}` of `{pkg}` is not registered in xtask/src/layers.rs"
                    ));
                    continue;
                };
                if dep_layer >= pkg_layer {
                    errors.push(format!(
                        "layer violation: `{pkg}` ({pkg_layer:?}) depends on `{dep}` ({dep_layer:?})"
                    ));
                }
            }
        }
    }

    errors
}

/// Minimal parser for `cargo metadata --no-deps --format-version 1` extracting
/// each package's `name` and its dependencies' `name` and `kind`.
fn parse_workspace_packages(json: &str) -> Result<HashMap<String, Vec<Dependency>>, String> {
    let packages_key = "\"packages\":[";
    let start = json
        .find(packages_key)
        .ok_or_else(|| "missing `packages` array in cargo metadata".to_string())?;
    let bytes = json.as_bytes();
    let mut i = start + packages_key.len();
    let mut result = HashMap::new();

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) == Some(&b']') {
            break;
        }
        if bytes.get(i) != Some(&b'{') {
            i += 1;
            continue;
        }
        let obj_end = find_matching_brace(bytes, i)?;
        let obj = &json[i..=obj_end];
        let name = extract_top_level_string(obj, "name")
            .ok_or_else(|| "package object missing `name`".to_string())?;
        let deps = extract_dependencies(obj);
        result.insert(name, deps);
        i = obj_end + 1;
    }

    Ok(result)
}

fn find_matching_brace(bytes: &[u8], open_idx: usize) -> Result<usize, String> {
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    let mut idx = open_idx;
    while idx < bytes.len() {
        let b = bytes[idx];
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else {
            match b {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Ok(idx);
                    }
                }
                _ => {}
            }
        }
        idx += 1;
    }
    Err("unterminated JSON object in cargo metadata".to_string())
}

fn find_matching_bracket(bytes: &[u8], open_idx: usize) -> Result<usize, String> {
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    let mut idx = open_idx;
    while idx < bytes.len() {
        let b = bytes[idx];
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else {
            match b {
                b'"' => in_str = true,
                b'[' => depth += 1,
                b']' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Ok(idx);
                    }
                }
                _ => {}
            }
        }
        idx += 1;
    }
    Err("unterminated JSON array in cargo metadata".to_string())
}

fn extract_top_level_string(obj: &str, key: &str) -> Option<String> {
    let pattern = format!("\"{key}\":\"");
    let pos = obj.find(&pattern)?;
    let rest = &obj[pos + pattern.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn extract_dependencies(pkg_obj: &str) -> Vec<Dependency> {
    let key = "\"dependencies\":[";
    let Some(start) = pkg_obj.find(key) else {
        return Vec::new();
    };
    let arr_open = start + key.len() - 1;
    let Ok(arr_end) = find_matching_bracket(pkg_obj.as_bytes(), arr_open) else {
        return Vec::new();
    };
    let arr = &pkg_obj[arr_open + 1..arr_end];
    let mut dependencies = Vec::new();
    let mut idx = 0usize;
    let bytes = arr.as_bytes();
    while idx < bytes.len() {
        if bytes[idx] == b'{'
            && let Ok(end) = find_matching_brace(bytes, idx)
        {
            let dep = &arr[idx..=end];
            if let Some(name) = extract_top_level_string(dep, "name") {
                let dev = extract_top_level_string(dep, "kind").as_deref() == Some("dev");
                dependencies.push(Dependency { name, dev });
            }
            idx = end + 1;
            continue;
        }
        idx += 1;
    }
    dependencies
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `cargo metadata` says of the UI crate with `storage` as a dependency of `kind`.
    fn ui_using_storage(kind: &str) -> Vec<String> {
        let json = format!(
            r#"{{"packages":[
                {{"name":"oeconomicae-storage","dependencies":[]}},
                {{"name":"oeconomicae-ui-egui","dependencies":[
                    {{"name":"oeconomicae-storage","req":"*","kind":{kind},"features":[]}}]}}
            ]}}"#
        );
        violations(&parse_workspace_packages(&json).unwrap())
    }

    #[test]
    fn the_screens_use_storage_only_in_their_tests() {
        assert_eq!(ui_using_storage(r#""dev""#), Vec::<String>::new());
        let errors = ui_using_storage("null");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("only through the engine"));
    }
}
