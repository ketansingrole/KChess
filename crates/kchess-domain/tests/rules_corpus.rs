#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]

mod corpus;

const MOVED: &[(&str, &str)] = &[
    (
        "validateOnlineEvent",
        "kchess-readers: tests/rules_corpus.rs",
    ),
    ("lichessError", "kchess-readers: tests/rules_corpus.rs"),
];

const SUPERSEDED_BY_ILLEGAL_SETUP: usize = 190;

const STACK_FOR_DEEPLY_NESTED_JSON: usize = 64 * 1024 * 1024;

use kchess_testkit::rules_corpus;

#[test]
fn every_method_answers_as_recorded() {
    std::thread::Builder::new()
        .stack_size(STACK_FOR_DEEPLY_NESTED_JSON)
        .spawn(check_the_corpus)
        .unwrap()
        .join()
        .unwrap();
}

fn check_the_corpus() {
    let mut cases = rules_corpus::cases().unwrap();
    let write = kchess_host::env::var("KCHESS_WRITE_CORPUS").as_deref() == Some("1");
    let mut differ = Vec::new();
    let mut checked = 0;
    let mut superseded = 0;
    for case in &mut cases {
        let method = case.method();
        if MOVED.iter().any(|(moved, _)| *moved == method) {
            continue;
        }
        let actual = rules_corpus::digest(&corpus::call(method, case.args()));
        if actual == format!("e:{}", kchess_domain::refusal::Refusal::IllegalSetup)
            && actual != case.recorded()
        {
            superseded += 1;
            continue;
        }
        checked += 1;
        if let Some(report) = case.differs(&actual) {
            if differ.len() < 20 {
                differ.push(report);
            }
            case.record(&actual);
        }
    }
    if write {
        rules_corpus::write(&cases).unwrap();
        return;
    }
    assert_eq!(
        checked + superseded,
        28_535,
        "the corpus checks {checked} cases"
    );
    assert_eq!(
        superseded, SUPERSEDED_BY_ILLEGAL_SETUP,
        "cases recorded with an illegal setup"
    );
    assert!(differ.is_empty(), "answers changed:\n{}", differ.join("\n"));
}
