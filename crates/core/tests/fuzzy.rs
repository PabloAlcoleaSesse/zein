use zein_core::fuzzy::score;

#[test]
fn needs_every_char_in_order() {
    assert_eq!(score("abc", "acb"), None);
    assert_eq!(score("x", "abc"), None);
    assert!(score("ac", "abc").is_some());
}

#[test]
fn empty_query_matches_everything() {
    assert!(score("", "anything").is_some());
}

#[test]
fn ignores_case() {
    assert!(score("READ", "readme.md").is_some());
    assert!(score("read", "README.md").is_some());
}

#[test]
fn prefers_runs_of_chars() {
    assert!(score("main", "src/main.rs") > score("main", "src/m_a_i_n.rs"));
}

#[test]
fn prefers_word_starts() {
    assert!(score("ab", "a_b.rs") > score("ab", "xaxb.rs"));
    assert!(score("fb", "FooBar.rs") > score("fb", "xfxxbx.rs"));
}

#[test]
fn prefers_shorter_text_for_the_same_match() {
    assert!(score("lib", "lib.rs") > score("lib", "lib_long_name_here.rs"));
}
