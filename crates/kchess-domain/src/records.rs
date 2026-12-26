pub mod accounts;
pub mod challenge;
pub mod context;
pub mod games;
pub mod ratings;
pub mod review;
pub mod studies;
pub mod time_control;

#[cfg(test)]
mod tests {
    use super::review;
    use crate::rules::INITIAL_FEN;
    use crate::variant::Variant;

    #[test]
    fn a_review_key_names_a_variant_only_when_its_rules_differ() {
        let key = |variant| review::review_key(INITIAL_FEN, &["e2e4", "e7e5"], variant);
        let standard = key(None);
        assert_eq!(key(Some(Variant::Standard)), standard);
        assert_eq!(key(Some(Variant::Chess960)), standard);
        let atomic = key(Some(Variant::Atomic));
        assert_ne!(atomic, standard);
        assert_ne!(key(Some(Variant::Crazyhouse)), atomic);
        assert_ne!(review::review_key(INITIAL_FEN, &["e2e4"], None), standard);
    }
}
