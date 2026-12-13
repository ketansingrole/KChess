#![allow(
    clippy::disallowed_types,
    reason = "the ledger is JSON beside the code it describes"
)]

use std::collections::BTreeSet;
use std::path::Path;

use kchess_contracts::CoreEvent;
use kchess_contracts::core_api::METHODS;
use serde_json::{Value, json};

const AUTHORITIES: &[&str] = &[
    "profile", "lichess", "chesscom", "engine", "host", "network", "core",
];
const EFFECTS: &[&str] = &["query", "command"];
const LIFETIMES: &[&str] = &["once", "streams", "background"];
const AUDIENCES: &[&str] = &["every client", "its connection", "one chosen client"];

fn ledger() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/call_ledger.json");
    let text = std::fs::read_to_string(&path).expect("the ledger reads");
    serde_json::from_str(&text).expect("the ledger is JSON")
}

fn one_of(faults: &mut Vec<String>, what: &str, value: &Value, allowed: &[&str]) {
    if !value.as_str().is_some_and(|value| allowed.contains(&value)) {
        faults.push(format!("{what} is {value}, not one of {allowed:?}"));
    }
}

struct Declared<'a> {
    name: &'a str,
    writes_profile: bool,
}

fn faults(methods: &[Declared], events: &[&str], ledger: &Value) -> Vec<String> {
    let mut faults = Vec::new();
    let empty = serde_json::Map::new();
    let listed = ledger["methods"].as_object().unwrap_or(&empty);
    let known: BTreeSet<&str> = methods.iter().map(|method| method.name).collect();
    for declared in methods {
        let method = declared.name;
        let Some(entry) = listed.get(method) else {
            faults.push(format!("{method} is not classified"));
            continue;
        };
        one_of(
            &mut faults,
            &format!("{method}'s authority"),
            &entry["authority"],
            AUTHORITIES,
        );
        one_of(
            &mut faults,
            &format!("{method}'s effect"),
            &entry["effect"],
            EFFECTS,
        );
        one_of(
            &mut faults,
            &format!("{method}'s lifetime"),
            &entry["lifetime"],
            LIFETIMES,
        );
        if !entry["replaySafe"].is_boolean() {
            faults.push(format!("{method} does not say whether it is replay-safe"));
        }
        let announces_change = entry["events"]
            .as_array()
            .is_some_and(|events| events.iter().any(|event| event == "profile:changed"));
        if declared.writes_profile && !announces_change {
            faults.push(format!(
                "{method} writes the profile but does not list profile:changed"
            ));
        }
        if declared.writes_profile && entry["effect"] == "query" {
            faults.push(format!("{method} writes the profile but is called a query"));
        }
        for event in entry["events"].as_array().into_iter().flatten() {
            if !event.as_str().is_some_and(|event| events.contains(&event)) {
                faults.push(format!("{method} names {event}, which is not an event"));
            }
        }
    }
    for method in listed.keys() {
        if !known.contains(method.as_str()) {
            faults.push(format!("{method} is classified but is not a core method"));
        }
    }
    let listed = ledger["events"].as_object().unwrap_or(&empty);
    for event in events {
        let Some(entry) = listed.get(*event) else {
            faults.push(format!("{event} is not classified"));
            continue;
        };
        one_of(
            &mut faults,
            &format!("{event}'s audience"),
            &entry["audience"],
            AUDIENCES,
        );
        match &entry["catchUp"] {
            Value::Null => {}
            Value::String(method) if known.contains(method.as_str()) => {}
            other => faults.push(format!(
                "{event} catches up with {other}, not a core method"
            )),
        }
    }
    for event in listed.keys() {
        if !events.contains(&event.as_str()) {
            faults.push(format!("{event} is classified but is not a core event"));
        }
    }
    faults
}

#[test]
fn every_core_method_and_event_is_classified() {
    let methods: Vec<Declared> = METHODS
        .iter()
        .map(|method| Declared {
            name: method.name,
            writes_profile: !method.writes.is_empty(),
        })
        .collect();
    let faults = faults(&methods, CoreEvent::NAMES, &ledger());
    assert!(
        faults.is_empty(),
        "classify each in tests/call_ledger.json:\n{}",
        faults.join("\n")
    );
}

#[test]
fn a_method_added_without_a_classification_is_caught() {
    let ledger = json!({
        "methods": {
            "known": {
                "authority": "profile",
                "effect": "query",
                "lifetime": "once",
                "events": ["known:changed"],
                "replaySafe": true
            },
            "gone": {
                "authority": "profile",
                "effect": "query",
                "lifetime": "once",
                "events": [],
                "replaySafe": true
            }
        },
        "events": {
            "known:changed": { "audience": "every client", "catchUp": "known" }
        }
    });

    let declared = [
        Declared {
            name: "known",
            writes_profile: true,
        },
        Declared {
            name: "added",
            writes_profile: false,
        },
    ];

    let faults = faults(&declared, &["known:changed", "added:event"], &ledger);

    assert_eq!(
        faults,
        [
            "known writes the profile but does not list profile:changed",
            "known writes the profile but is called a query",
            "added is not classified",
            "gone is classified but is not a core method",
            "added:event is not classified",
        ]
    );
}
