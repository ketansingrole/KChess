use std::path::{Path, PathBuf};

pub use serde::Serialize;

#[macro_export]
macro_rules! wire_recordings {
    () => {
        #[allow(unused_imports, reason = "each test binary uses part of the checks")]
        pub use $crate::wire::assert_recorded;

        #[allow(dead_code, reason = "each test binary uses part of the checks")]
        pub fn assert_wire(name: &str, answer: &impl $crate::wire::Serialize) {
            $crate::wire::assert_in(env!("CARGO_MANIFEST_DIR"), name, answer);
        }

        #[allow(dead_code, reason = "each test binary uses part of the checks")]
        pub fn assert_wire_steady(
            name: &str,
            answer: &impl $crate::wire::Serialize,
            paths: &[&str],
        ) {
            $crate::wire::assert_in(
                env!("CARGO_MANIFEST_DIR"),
                name,
                &$crate::wire::steadied(answer, paths),
            );
        }

        #[test]
        fn every_recording_is_named_by_a_test() {
            $crate::wire::assert_all_named(env!("CARGO_MANIFEST_DIR"));
        }
    };
}

fn recording(crate_dir: &str, name: &str) -> PathBuf {
    PathBuf::from(crate_dir)
        .join("tests/wire")
        .join(format!("{name}.json"))
}

pub fn assert_all_named(crate_dir: &str) {
    let own = Path::new(crate_dir).join("tests");
    let mut sources = String::new();
    read_sources(&own, &mut sources);
    read_sources(&own.join("../../kchess-core/tests"), &mut sources);
    let unnamed: Vec<String> = std::fs::read_dir(own.join("wire"))
        .expect("the recordings")
        .map(|entry| entry.expect("a recording").file_name())
        .map(|file| file.to_string_lossy().trim_end_matches(".json").to_string())
        .filter(|name| !sources.contains(&format!("\"{name}\"")))
        .collect();
    assert!(
        unnamed.is_empty(),
        "no test compares these recordings, delete them or test them: {unnamed:?}"
    );
}

fn read_sources(folder: &Path, sources: &mut String) {
    for entry in std::fs::read_dir(folder).expect("the tests") {
        let path = entry.expect("a test").path();
        if path.is_dir() {
            read_sources(&path, sources);
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            sources.push_str(&std::fs::read_to_string(&path).expect("a test"));
        }
    }
}

pub fn assert_in(crate_dir: &str, name: &str, answer: &impl Serialize) {
    assert_recorded(&recording(crate_dir, name), name, answer);
}

pub fn assert_recorded(path: &Path, name: &str, answer: &impl Serialize) {
    let sent = serde_json::to_string(answer).expect("the answer is JSON");
    if kchess_host::env::var_os("KCHESS_WRITE_WIRE").is_some() {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder is made");
        std::fs::write(path, format!("{sent}\n")).expect("the recording is written");
        return;
    }
    let recorded = std::fs::read_to_string(path)
        .unwrap_or_else(|cause| panic!("no recording {}: {cause}", path.display()));
    assert_eq!(
        sent,
        recorded.trim_end_matches('\n'),
        "{name}: the answer's bytes changed"
    );
}

pub fn steadied(answer: &impl Serialize, paths: &[&str]) -> serde_json::Value {
    let mut value = serde_json::to_value(answer).expect("the answer is JSON");
    for path in paths {
        let keys: Vec<&str> = path.split('/').collect();
        steady(&mut value, &keys);
    }
    value
}

fn steady(value: &mut serde_json::Value, keys: &[&str]) {
    use serde_json::{Value, json};
    match keys.split_first() {
        None => {
            let replaced = match &*value {
                Value::Number(n) if n.is_f64() => json!(0.0),
                Value::Number(_) => json!(0),
                Value::String(_) => json!("…"),
                _ => return,
            };
            *value = replaced;
        }
        Some((&"*", rest)) => {
            if let Value::Array(items) = value {
                for item in items {
                    steady(item, rest);
                }
            }
        }
        Some((key, rest)) => {
            if let Some(inner) = value.get_mut(*key) {
                steady(inner, rest);
            }
        }
    }
}
