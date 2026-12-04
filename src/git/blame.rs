#[derive(Debug, Clone, Default)]
pub struct BlameEntry {
    pub commit_short: String,
    pub author: String,
    pub line: usize,
    /// Commit time, in seconds since the Unix epoch.
    pub time: i64,
    /// First line of the commit message.
    pub summary: String,
    /// False for a line changed since the last commit (saved or not).
    pub committed: bool,
}

impl BlameEntry {
    /// What the end of the caret's line shows: who last changed it, when
    /// and why, relative to `now` (seconds since the epoch).
    pub fn inline_text(&self, now: i64) -> String {
        if !self.committed {
            return "You • Uncommitted changes".to_string();
        }
        let mut text = format!("{}, {}", self.author, relative_time(now - self.time));
        if !self.summary.is_empty() {
            text.push_str(" • ");
            text.push_str(&self.summary);
        }
        text
    }
}

/// "3 days ago" for `secs` seconds ago.
pub fn relative_time(secs: i64) -> String {
    const MIN: i64 = 60;
    const HOUR: i64 = 60 * MIN;
    const DAY: i64 = 24 * HOUR;
    const MONTH: i64 = 30 * DAY;
    const YEAR: i64 = 365 * DAY;
    let (n, unit) = match secs.max(0) {
        s if s < MIN => return "just now".to_string(),
        s if s < HOUR => (s / MIN, "minute"),
        s if s < DAY => (s / HOUR, "hour"),
        s if s < MONTH => (s / DAY, "day"),
        s if s < YEAR => (s / MONTH, "month"),
        s => (s / YEAR, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// Blame `path` as it is on disk.
#[cfg(test)]
fn blame_file(path: &std::path::Path) -> Vec<BlameEntry> {
    match std::fs::read(path) {
        Ok(bytes) => blame_text(path, &String::from_utf8_lossy(&bytes)),
        Err(_) => vec![],
    }
}

/// Blame `content`, the text of `path` in the editor (saved or not), one
/// entry per line: lines that differ from the last commit are not committed.
/// Empty when the file is not in a repository's history.
pub fn blame_text(path: &std::path::Path, content: &str) -> Vec<BlameEntry> {
    let Ok(repo) = git2::Repository::discover(path) else {
        return vec![];
    };
    let Some(workdir) = repo.workdir() else {
        return vec![];
    };
    let Some(rel) = super::relative_to_workdir(path, workdir) else {
        return vec![];
    };
    let Ok(base) = repo.blame_file(&rel, None) else {
        return vec![];
    };
    let entries = blame_buffer(&repo, &base, content);
    // The editor keeps LF line ends; a file committed with CRLF ones would
    // differ on every line.
    if !content.contains('\r') && entries.iter().all(|e| !e.committed) {
        let crlf = content.replace('\n', "\r\n");
        let retry = blame_buffer(&repo, &base, &crlf);
        if retry.iter().any(|e| e.committed) {
            return retry;
        }
    }
    entries
}

fn blame_buffer(repo: &git2::Repository, base: &git2::Blame, content: &str) -> Vec<BlameEntry> {
    let Ok(blame) = base.blame_buffer(content.as_bytes()) else {
        return vec![];
    };
    // Author, time and summary of each commit, read from the commit itself: a
    // hunk libgit2 split around an edit has the commit id but no signature
    // (`final_signature()` then reads a null pointer and the app dies).
    let mut commits: std::collections::HashMap<git2::Oid, (String, i64, String)> =
        Default::default();
    let mut entries = Vec::new();
    for hunk in blame.iter() {
        let commit_id = hunk.final_commit_id();
        let committed = !commit_id.is_zero();
        let (author, time, summary) = if committed {
            commits
                .entry(commit_id)
                .or_insert_with(|| match repo.find_commit(commit_id) {
                    Ok(c) => (
                        String::from_utf8_lossy(c.author().name_bytes()).into_owned(),
                        c.author().when().seconds(),
                        c.summary().unwrap_or_default().to_string(),
                    ),
                    Err(_) => Default::default(),
                })
                .clone()
        } else {
            Default::default()
        };
        let entry = BlameEntry {
            commit_short: commit_id.to_string().chars().take(7).collect(),
            author,
            line: 0,
            time,
            summary,
            committed,
        };
        let start_line = hunk.final_start_line(); // 1-indexed
        for i in 0..hunk.lines_in_hunk() {
            entries.push(BlameEntry {
                line: start_line + i - 1, // convert to 0-indexed
                ..entry.clone()
            });
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::TestRepo;

    /// Absolute path of `rel` as libgit2 sees the workdir (avoids 8.3 /
    /// symlinked temp-dir mismatches).
    fn abs(r: &TestRepo, rel: &str) -> std::path::PathBuf {
        r.repo.workdir().unwrap().join(rel)
    }

    #[test]
    fn an_edit_inside_a_committed_block_keeps_its_author_on_both_sides() {
        // libgit2 splits the committed hunk around the new line and gives the
        // second half no signature: reading it crashed the app.
        let r = TestRepo::new();
        r.write(
            "f.txt", "a
b
c
d
",
        );
        let c1 = r.commit_as("first", "Alice");
        let entries = blame_text(
            &abs(&r, "f.txt"),
            "a
b
NEW
c
d
",
        );
        let who: Vec<(usize, &str, bool)> = entries
            .iter()
            .map(|e| (e.line, e.author.as_str(), e.committed))
            .collect();
        assert_eq!(
            who,
            [
                (0, "Alice", true),
                (1, "Alice", true),
                (2, "", false),
                (3, "Alice", true),
                (4, "Alice", true),
            ]
        );
        assert!(entries[3].time > 0);
        assert_eq!(entries[4].commit_short, c1.to_string()[..7]);
    }

    #[test]
    fn blame_attributes_each_line_to_its_last_commit() {
        let r = TestRepo::new();
        r.write("f.txt", "one\ntwo\nthree\n");
        let c1 = r.commit_as("first", "Alice");
        r.write("f.txt", "one\nTWO\nthree\nfour\n");
        let c2 = r.commit_as("second", "Bob");

        let mut entries = blame_file(&abs(&r, "f.txt"));
        entries.sort_by_key(|e| e.line);
        let lines: Vec<usize> = entries.iter().map(|e| e.line).collect();
        assert_eq!(lines, [0, 1, 2, 3], "0-indexed, one entry per line");
        let short1 = c1.to_string()[..7].to_string();
        let short2 = c2.to_string()[..7].to_string();
        let who: Vec<(&str, &str)> = entries
            .iter()
            .map(|e| (e.commit_short.as_str(), e.author.as_str()))
            .collect();
        assert_eq!(
            who,
            [
                (short1.as_str(), "Alice"),
                (short2.as_str(), "Bob"),
                (short1.as_str(), "Alice"),
                (short2.as_str(), "Bob"),
            ]
        );
    }

    #[test]
    fn blame_in_subdirectory() {
        let r = TestRepo::new();
        r.write("src/lib.rs", "a\nb\n");
        r.commit_as("init", "Carol");
        let entries = blame_file(&abs(&r, "src/lib.rs"));
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|e| e.author == "Carol"));
    }

    #[test]
    fn untracked_or_missing_file_yields_nothing() {
        let r = TestRepo::new();
        r.write("a.txt", "x\n");
        r.commit_all("init");
        r.write("new.txt", "untracked\n");
        assert!(blame_file(&abs(&r, "new.txt")).is_empty());
        assert!(blame_file(&abs(&r, "missing.txt")).is_empty());
    }

    #[test]
    fn relative_path_outside_workdir_yields_nothing() {
        let r = TestRepo::new();
        r.write("a.txt", "x\n");
        r.commit_all("init");
        // Discoverable from the process CWD only if the CWD is a repo; a
        // relative path never strips the absolute workdir prefix.
        assert!(blame_file(std::path::Path::new("a.txt")).is_empty());
    }

    #[test]
    fn non_repo_or_bare_repo_yields_nothing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), "x").unwrap();
        if git2::Repository::discover(dir.path()).is_err() {
            assert!(blame_file(&dir.path().join("f.txt")).is_empty());
        }
        let (bare, _) = crate::git::tests::bare_origin();
        assert!(blame_file(bare.path()).is_empty());
    }

    #[test]
    fn unsaved_text_marks_its_changed_lines_uncommitted() {
        let r = TestRepo::new();
        r.write("f.txt", "one\ntwo\n");
        r.commit_as("first", "Alice");
        let entries = blame_text(&abs(&r, "f.txt"), "zero\none\ntwo\n");
        let committed: Vec<bool> = entries.iter().map(|e| e.committed).collect();
        assert_eq!(committed, [false, true, true]);
        assert_eq!(entries[1].line, 1);
        assert_eq!(entries[1].author, "Alice");
        assert_eq!(entries[1].summary, "first");
        assert_eq!(entries[0].inline_text(0), "You • Uncommitted changes");
    }

    #[test]
    fn inline_text_names_the_author_when_and_why() {
        let e = BlameEntry {
            author: "Alice".into(),
            time: 1_000,
            summary: "Fix the parser".into(),
            committed: true,
            ..Default::default()
        };
        assert_eq!(
            e.inline_text(1_000 + 3 * 86_400),
            "Alice, 3 days ago • Fix the parser"
        );
    }

    #[test]
    fn relative_times() {
        assert_eq!(relative_time(-5), "just now");
        assert_eq!(relative_time(59), "just now");
        assert_eq!(relative_time(60), "1 minute ago");
        assert_eq!(relative_time(2 * 3600), "2 hours ago");
        assert_eq!(relative_time(40 * 86_400), "1 month ago");
        assert_eq!(relative_time(800 * 86_400), "2 years ago");
    }
}
