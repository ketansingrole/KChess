use super::*;
use crate::comments;

#[test]
fn rust_code_carries_no_comments() {
    let files = comments::sources(&root()).unwrap();
    assert!(files.len() > 100, "only {} sources found", files.len());
    let commented = comments::counts(&files);
    assert!(
        commented.is_empty(),
        "Rust code carries no comments (tooling/xtask/src/boundaries/no_comments.rs): say it in a \
         name, a type or a test, file the shortcut as an issue, or record the decision in \
         docs/adr/ (the /delete-comment skill). Only `// SAFETY:`, `/// # Safety` and \
         `// gpui-lints: allow(…)` stay. Comment lines in each file: {commented:#?}"
    );
}
