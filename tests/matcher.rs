use vroom_vroom::matcher::Matcher;

fn rank(query: &str, items: &[&str]) -> Vec<String> {
    let items: Vec<String> = items.iter().map(|s| s.to_string()).collect();
    Matcher::new()
        .rank_all(query, &items)
        .into_iter()
        .map(|m| items[m.idx as usize].clone())
        .collect()
}

#[test]
fn contiguous_and_boundary_matches_rank_first() {
    let ranked = rank(
        "proj",
        &["a/p/r/o/j", "some/deep/projects", "projects", "xprojx"],
    );
    assert_eq!(ranked[..2], ["projects", "some/deep/projects"]);
}

#[test]
fn non_matches_are_filtered_out() {
    assert_eq!(rank("zzz", &["alpha", "beta"]), Vec::<String>::new());
}

#[test]
fn shorter_path_wins_ties() {
    assert_eq!(
        rank("src", &["src/long/path", "src"]),
        ["src", "src/long/path"]
    );
}

#[test]
fn multi_term_queries_match_all_terms() {
    assert_eq!(
        rank("api docs", &["docs/api", "docs/guide", "src/api"]),
        ["docs/api"]
    );
}

#[test]
fn fzf_operators() {
    assert_eq!(rank("^src", &["src/a", "lib/src"]), ["src/a"]);
    assert_eq!(rank("!test", &["src", "tests"]), ["src"]);
}
