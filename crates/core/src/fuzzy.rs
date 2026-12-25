//! Fuzzy match of a query against a text, for the file finder and the command palette.

/// Score of `query` as a subsequence of `text`. Higher is better. `None` means no match.
/// Runs of matched chars and matches at the start of a word score more.
pub fn score(query: &str, text: &str) -> Option<i64> {
    let low = |c: char| c.to_lowercase().next().unwrap_or(c);
    let q: Vec<char> = query.chars().map(low).collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = text.chars().collect();
    let tl: Vec<char> = t.iter().copied().map(low).collect();

    // Quick reject: every query char must appear in order.
    let mut it = tl.iter();
    if !q.iter().all(|c| it.any(|x| x == c)) {
        return None;
    }

    let bonus = |j: usize| -> i64 {
        match j.checked_sub(1).map(|p| t[p]) {
            None => 8,
            Some('/' | '_' | '-' | '.' | ' ') => 8,
            Some(p) if p.is_lowercase() && t[j].is_uppercase() => 6,
            _ => 0,
        }
    };

    // prev[j]: best score with the last matched query char at text position j.
    let mut prev: Vec<Option<i64>> = (0..t.len())
        .map(|j| (tl[j] == q[0]).then(|| 10 + bonus(j)))
        .collect();
    for &qc in &q[1..] {
        let mut cur = vec![None; t.len()];
        // Best of `prev[k] + k` over k <= j - 2. A gap costs 1 per skipped char.
        let mut gap_best: Option<i64> = None;
        for j in 1..t.len() {
            if j >= 2
                && let Some(p) = prev[j - 2]
            {
                gap_best = gap_best.max(Some(p + (j - 2) as i64));
            }
            if tl[j] != qc {
                continue;
            }
            let run = prev[j - 1].map(|p| p + 15);
            let gap = gap_best.map(|g| g - (j as i64 - 1));
            cur[j] = run.max(gap).map(|s| s + 10 + bonus(j));
        }
        prev = cur;
    }
    prev.into_iter()
        .flatten()
        .max()
        .map(|s| s - t.len() as i64 / 4)
}
