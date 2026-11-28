// Real git in throwaway repositories, with Claude sessions written by hand
// in a fake home (the fixture in edits.rs's tests).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;

use super::*;
use crate::edits::tests::{Fixture, append, call, created, git, outcome, prompt, result};

// A repository in the fixture's home with `files` committed, or None when
// there is no git to run. The folder as the sessions name it: a temporary
// folder's full name (macOS's /private/var, Windows' long user name), but
// never the `\\?\` prefix std's canonicalize puts on Windows. Git for
// Windows turns on core.autocrlf for everyone; these files are written with
// `\n`, as a checkout without it would have them.
fn repo(f: &Fixture, files: &[(&str, &str)]) -> Option<PathBuf> {
    let repo = crate::platform::canonical(&f.dir("app"));
    if !git(&repo, &["init", "-q"]) {
        return None;
    }
    for (k, v) in [
        ("user.name", "t"),
        ("user.email", "t@t"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        assert!(git(&repo, &["config", k, v]));
    }
    for (name, text) in files {
        write(&repo, name, text);
    }
    assert!(git(&repo, &["add", "-A"]));
    // Before any edit the fixture's sessions make.
    dated(&repo, "base", 1_789_990_000);
    Some(repo)
}

// What is staged committed as `message`, dated `secs`: an edit counts as
// made after a commit by the clock, as on a real computer.
fn dated(repo: &Path, message: &str, secs: i64) {
    let date = format!("@{secs} +0000");
    let ok = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["commit", "-qm", message])
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok);
}

// The plan's commits, as which session and which files.
fn shape(plan: &Plan) -> Vec<(Option<&str>, Vec<&str>)> {
    plan.commits
        .iter()
        .map(|c| {
            (
                c.by.as_ref().map(|b| b.session.id.as_str()),
                c.files.iter().map(|f| f.path.as_str()).collect(),
            )
        })
        .collect()
}

fn planned(f: &Fixture, dir: &Path) -> Result<Plan, Problem> {
    plan(&f.roots(), dir, &Cache::default(), &Progress::default())
}

fn write(repo: &Path, name: &str, text: &str) {
    let path = repo.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn out(repo: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).into_owned()
}

// A Claude session that edits `name` from `old` to `new` after being asked
// `asked`, and the file left that way.
fn edit(f: &mut Fixture, repo: &Path, id: &str, asked: &str, name: &str, old: &str, new: &str) {
    let file = repo.join(name);
    let s = f.claude(repo, id);
    let lines = [
        prompt(f, repo, asked),
        call(
            f,
            repo,
            &format!("{id}-t"),
            "Edit",
            json!({"file_path": file, "old_string": old, "new_string": new}),
        ),
        result(f, &format!("{id}-t"), outcome(&file, old, new), false),
    ];
    append(&s, &lines);
    write(repo, name, new);
}

fn create(f: &mut Fixture, repo: &Path, id: &str, asked: &str, name: &str, text: &str) {
    let file = repo.join(name);
    let s = f.claude(repo, id);
    let lines = [
        prompt(f, repo, asked),
        call(
            f,
            repo,
            &format!("{id}-w"),
            "Write",
            json!({"file_path": file, "content": text}),
        ),
        result(f, &format!("{id}-w"), created(&file, text), false),
    ];
    append(&s, &lines);
    write(repo, name, text);
}

fn subjects(repo: &Path) -> Vec<String> {
    out(repo, &["log", "--format=%s"])
        .lines()
        .map(String::from)
        .collect()
}

#[test]
fn each_session_gets_its_own_commit_and_the_rest_one_more() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n"), ("b.rs", "b\n"), ("c.md", "c\n")]) else {
        return;
    };
    edit(
        &mut f,
        &repo,
        "aaaa-0001",
        "make a better",
        "a.rs",
        "a\n",
        "a\nbetter a\n",
    );
    edit(
        &mut f,
        &repo,
        "bbbb-0002",
        "fix b",
        "b.rs",
        "b\n",
        "b fixed\n",
    );
    // You changed c.md yourself.
    write(&repo, "c.md", "c\nmine\n");
    let before = out(&repo, &["status", "--porcelain"]);

    let plan = planned(&f, &repo).unwrap();
    assert_eq!(plan.branch, "main");
    let by: Vec<Option<&str>> = plan
        .commits
        .iter()
        .map(|c| c.by.as_ref().map(|b| b.session.id.as_str()))
        .collect();
    assert_eq!(by, [Some("aaaa-0001"), Some("bbbb-0002"), None]);
    assert!(plan.commits[0].message.starts_with("Make a better\n\n"));
    assert!(plan.commits[0].message.contains("claude session aaaa-0001"));
    assert!(plan.commits[1].message.starts_with("Fix b\n"));
    assert_eq!(plan.commits[2].message, NOBODY);
    assert_eq!(
        plan.commits[0].files,
        [Count {
            path: "a.rs".into(),
            added: 1,
            removed: 0
        }]
    );
    // Planning changes nothing.
    assert_eq!(out(&repo, &["status", "--porcelain"]), before);
    assert_eq!(subjects(&repo), ["base"]);

    let made = commit(&plan, None).unwrap();
    assert_eq!((made.commits.len(), made.stale), (3, None));
    assert_eq!(subjects(&repo), [NOBODY, "Fix b", "Make a better", "base"]);
    assert_eq!(
        out(&repo, &["show", "--format=", "--name-only", "HEAD~2"]),
        "a.rs\n"
    );
    assert_eq!(
        out(&repo, &["show", "--format=", "--name-only", "HEAD"]),
        "c.md\n"
    );
    // The working tree is as it was and all of it is committed.
    assert_eq!(fs::read_to_string(repo.join("c.md")).unwrap(), "c\nmine\n");
    assert_eq!(out(&repo, &["status", "--porcelain"]), "");
}

#[test]
fn two_sessions_in_one_file_are_split_by_their_lines() {
    let mut f = Fixture::new();
    let base = "one\ntwo\nthree\nfour\nfive\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let v1 = "one\nONE more\ntwo\nthree\nfour\nfive\n";
    edit(&mut f, &repo, "aaaa-0001", "add to one", "a.rs", base, v1);
    let v2 = "one\nONE more\ntwo\nthree\nfour\nfive\nsix from b\n";
    edit(&mut f, &repo, "bbbb-0002", "add six", "a.rs", v1, v2);

    let plan = planned(&f, &repo).unwrap();
    assert_eq!(plan.commits.len(), 2);
    commit(&plan, None).unwrap();
    assert_eq!(out(&repo, &["show", "HEAD~1:a.rs"]), v1);
    assert_eq!(out(&repo, &["show", "HEAD:a.rs"]), v2);
    assert_eq!(subjects(&repo), ["Add six", "Add to one", "base"]);
}

#[test]
fn a_change_with_two_authors_in_it_commits_nothing_and_says_where() {
    let mut f = Fixture::new();
    let base = "fn a() {\n    old();\n}\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let v1 = "fn a() {\n    first();\n    second();\n}\n";
    edit(&mut f, &repo, "aaaa-0001", "rewrite a", "a.rs", base, v1);
    // You then rewrote one of its lines.
    write(&repo, "a.rs", "fn a() {\n    first();\n    my_own();\n}\n");
    let head = out(&repo, &["rev-parse", "HEAD"]);

    let err = planned(&f, &repo).unwrap_err();
    let Problem::Tangled(t) = &err else {
        panic!("{err:?}");
    };
    assert_eq!(t[0].path, "a.rs");
    assert_eq!(t[0].line, 2);
    assert_eq!(t[0].authors, ["claude aaaa-000", "no session"]);
    assert!(err.message().contains("committed nothing"));
    assert_eq!(out(&repo, &["rev-parse", "HEAD"]), head);
}

#[test]
fn lines_from_a_session_kennel_cant_fully_read_commit_nothing_and_say_whose() {
    let mut f = Fixture::new();
    let base = "fn a() {}\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let v1 = "fn a() {}\nfn s_one() {}\nfn s_two() {}\n";
    edit(&mut f, &repo, "aaaa-0001", "add s", "a.rs", base, v1);
    let v2 = "fn a() {}\nfn s_one() {}\nfn s_two() {}\nfn u_one() {}\nfn u_two() {}\n";
    edit(&mut f, &repo, "bbbb-0002", "add u", "a.rs", v1, v2);
    // Two more edits of its, with results in a shape kennel doesn't know,
    // leave the whole session unread.
    let other = repo.join("c.rs");
    let odd = |f: &mut Fixture, id: &str| {
        let input = json!({"file_path": other, "old_string": "x", "new_string": "y"});
        [
            call(f, &repo, id, "Edit", input),
            json!({"type": "user", "timestamp": f.tick(), "message": 5,
                "result": {"type": "tool_result", "tool_use_id": id}}),
        ]
    };
    let mut lines = odd(&mut f, "bbbb-o1").to_vec();
    lines.extend(odd(&mut f, "bbbb-o2"));
    append(&f.claude(&repo, "bbbb-0002"), &lines);
    let head = out(&repo, &["rev-parse", "HEAD"]);

    let err = planned(&f, &repo).unwrap_err();
    assert_eq!(err, Problem::Unread(vec!["claude bbbb-000".into()]));
    assert!(err.message().contains("committed nothing"));
    assert_eq!(out(&repo, &["rev-parse", "HEAD"]), head);
}

#[test]
fn new_files_nobody_wrote_are_left_out_and_ones_a_session_wrote_go_in() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n")]) else {
        return;
    };
    create(
        &mut f,
        &repo,
        "aaaa-0001",
        "write lib",
        "src/lib.rs",
        "pub fn lib() {}\n",
    );
    write(&repo, ".env", "TOKEN=1\n");

    let plan = planned(&f, &repo).unwrap();
    assert_eq!(plan.left_out, [".env"]);
    assert_eq!(plan.commits.len(), 1);
    commit(&plan, None).unwrap();
    assert_eq!(
        out(&repo, &["show", "HEAD:src/lib.rs"]),
        "pub fn lib() {}\n"
    );
    assert_eq!(out(&repo, &["status", "--porcelain"]), "?? .env\n");
}

#[test]
fn deleted_files_and_edited_messages_are_committed() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n"), ("gone.txt", "x\n")]) else {
        return;
    };
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    fs::remove_file(repo.join("gone.txt")).unwrap();
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(plan.commits.len(), 2);
    let messages = ["Mine\n".to_string(), String::new()];
    commit(&plan, Some(&messages)).unwrap();
    assert_eq!(subjects(&repo), [NOBODY, "Mine", "base"]);
    assert_eq!(out(&repo, &["ls-files"]), "a.rs\n");
    assert_eq!(out(&repo, &["status", "--porcelain"]), "");
}

#[test]
fn nothing_is_committed_when_the_branch_or_a_file_moved_after_the_plan() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n"), ("b.rs", "b\n")]) else {
        return;
    };
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    let first = planned(&f, &repo).unwrap();
    // An agent goes on writing.
    write(&repo, "a.rs", "a3\n");
    assert_eq!(
        commit(&first, None).unwrap_err(),
        Problem::Changed("a.rs".into())
    );
    assert_eq!(subjects(&repo), ["base"]);

    write(&repo, "a.rs", "a2\n");
    let second = planned(&f, &repo).unwrap();
    write(&repo, "b.rs", "b2\n");
    assert!(git(&repo, &["commit", "-qam", "someone else"]));
    assert_eq!(commit(&second, None).unwrap_err(), Problem::Moved);
    assert_eq!(subjects(&repo), ["someone else", "base"]);
    assert_eq!(fs::read_to_string(repo.join("a.rs")).unwrap(), "a2\n");
}

#[test]
fn staged_changes_a_detached_head_and_a_clean_tree_are_refused() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n")]) else {
        return;
    };
    assert_eq!(planned(&f, &repo).unwrap_err(), Problem::Clean);
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    assert!(git(&repo, &["add", "a.rs"]));
    assert_eq!(planned(&f, &repo).unwrap_err(), Problem::Staged);
    assert!(git(&repo, &["reset", "-q"]));
    assert!(git(&repo, &["checkout", "-q", "--detach"]));
    assert_eq!(planned(&f, &repo).unwrap_err(), Problem::Detached);
    assert_eq!(fs::read_to_string(repo.join("a.rs")).unwrap(), "a2\n");
    let outside = f.dir("plain");
    assert_eq!(planned(&f, &outside).unwrap_err(), Problem::NotGit);
}

#[test]
fn a_deletion_goes_to_the_session_whose_edit_took_the_lines_out() {
    let mut f = Fixture::new();
    let base = "keep\ndrop me\nkeep too\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    edit(
        &mut f,
        &repo,
        "aaaa-0001",
        "drop it",
        "a.rs",
        base,
        "keep\nkeep too\n",
    );
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(plan.commits.len(), 1);
    assert_eq!(
        plan.commits[0].by.as_ref().map(|b| b.session.id.as_str()),
        Some("aaaa-0001")
    );
    assert_eq!(plan.commits[0].files[0].removed, 1);
}

#[test]
fn insertions_from_two_authors_in_one_place_are_split_in_order() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "top\nend\n")]) else {
        return;
    };
    let v1 = "top\nfrom a 1\nfrom a 2\nend\n";
    edit(
        &mut f,
        &repo,
        "aaaa-0001",
        "add a",
        "a.rs",
        "top\nend\n",
        v1,
    );
    write(&repo, "a.rs", "top\nfrom a 1\nfrom a 2\nmy line\nend\n");
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(plan.commits.len(), 2);
    commit(&plan, None).unwrap();
    assert_eq!(out(&repo, &["show", "HEAD~1:a.rs"]), v1);
    assert_eq!(
        out(&repo, &["show", "HEAD:a.rs"]),
        "top\nfrom a 1\nfrom a 2\nmy line\nend\n"
    );
}

#[test]
fn files_git_converts_line_endings_of_are_committed_the_way_git_adds_them() {
    let mut f = Fixture::new();
    let Some(repo) = repo(
        &f,
        &[
            (".gitattributes", "*.txt text eol=crlf\n"),
            ("a.txt", "one\r\ntwo\r\n"),
        ],
    ) else {
        return;
    };
    let v1 = "one\r\nfrom a\r\ntwo\r\n";
    edit(
        &mut f,
        &repo,
        "aaaa-0001",
        "add to a",
        "a.txt",
        "one\r\ntwo\r\n",
        v1,
    );
    write(&repo, "a.txt", "one\r\nfrom a\r\ntwo\r\nmine\r\n");
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(plan.commits.len(), 2);
    commit(&plan, None).unwrap();
    assert_eq!(
        out(&repo, &["cat-file", "blob", "HEAD~1:a.txt"]),
        "one\nfrom a\ntwo\n"
    );
    assert_eq!(out(&repo, &["status", "--porcelain"]), "");
}

#[test]
fn content_puts_in_only_the_pieces_up_to_a_step() {
    let old: Vec<String> = ["a\n", "b\n", "c\n"].map(String::from).to_vec();
    let pieces = vec![
        Piece {
            old: 0..1,
            new: vec!["A\n".into()],
            step: 1,
        },
        Piece {
            old: 2..2,
            new: vec!["x\n".into()],
            step: 0,
        },
        Piece {
            old: 2..2,
            new: vec!["y\n".into()],
            step: 1,
        },
        Piece {
            old: 2..3,
            new: vec![],
            step: 0,
        },
    ];
    assert_eq!(content(&old, &pieces, 0), "a\nb\nx\n");
    assert_eq!(content(&old, &pieces, 1), "A\nb\nx\ny\n");
}

#[test]
fn subjects_come_from_the_first_line_of_the_prompt() {
    assert_eq!(
        subject("\n  fix the login page\nand more").unwrap(),
        "Fix the login page"
    );
    assert_eq!(subject("   \n"), None);
    let long = "x".repeat(200);
    assert_eq!(subject(&long).unwrap().chars().count(), SUBJECT);
}

#[test]
fn a_subject_keeps_no_escape_sequence_from_the_prompt() {
    let pasted = "\x1b]52;c;aGk=\x07 fix login \x1b]0;x\x07";
    let line = subject(pasted).unwrap();
    assert!(!line.chars().any(char::is_control), "{line:?}");
    assert_eq!(line, "^[]52;c;aGk=^G fix login ^[]0;x^G");
}

// A Claude session whose shell command `command` changed `name` from `old`
// to `new`, as Claude logs it beside the output, and the file left that way.
fn shell(f: &mut Fixture, repo: &Path, id: &str, command: &str, name: &str, old: &str, new: &str) {
    let file = repo.join(name);
    let s = f.claude(repo, id);
    let tool = format!("{id}-{name}");
    let hunks = outcome(&file, old, new)["structuredPatch"].clone();
    let lines = [
        prompt(f, repo, &format!("run {command}")),
        call(f, repo, &tool, "Bash", json!({"command": command})),
        json!({
            "type": "user",
            "timestamp": f.tick(),
            "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": tool, "content": "", "is_error": false},
            ]},
            "toolUseResult": {"stdout": "", "bashEditDiff": {
                "files": [{"filePath": file, "hunks": hunks}], "moreFiles": 0,
            }},
        }),
    ];
    append(&s, &lines);
    write(repo, name, new);
}

fn sh(dir: &Path, program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .current_dir(dir)
        .args(args)
        .status()
        .is_ok_and(|s| s.success())
}

// A shell script at `path`, or false when it can't be made runnable.
fn script(path: &Path, body: &str) -> bool {
    fs::write(path, format!("#!/bin/sh\n{body}")).unwrap();
    sh(Path::new("."), "chmod", &["+x", &path.to_string_lossy()])
}

#[test]
fn lines_a_sessions_git_command_brought_in_are_nobodys() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n"), ("b.rs", "b\n")]) else {
        return;
    };
    // Someone else's line, brought in from another branch.
    shell(
        &mut f,
        &repo,
        "aaaa-0001",
        "git checkout feature -- a.rs",
        "a.rs",
        "a\n",
        "a\ntheirs\n",
    );
    // Its own, from a script.
    shell(
        &mut f,
        &repo,
        "aaaa-0001",
        "python3 fix.py",
        "b.rs",
        "b\n",
        "b\nmine\n",
    );
    let plan = planned(&f, &repo).unwrap();
    let by: Vec<(Option<&str>, Vec<&str>)> = plan
        .commits
        .iter()
        .map(|c| {
            (
                c.by.as_ref().map(|b| b.session.id.as_str()),
                c.files.iter().map(|f| f.path.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(
        by,
        [(Some("aaaa-0001"), vec!["b.rs"]), (None, vec!["a.rs"])]
    );
}

#[test]
fn a_line_a_session_only_reindented_is_not_its_to_take_out() {
    let mut f = Fixture::new();
    let base = "a\ndrop me\nb\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    // Its edit took the line out and put it back, indented.
    edit(
        &mut f,
        &repo,
        "aaaa-0001",
        "indent it",
        "a.rs",
        base,
        "a\n  drop me\nb\n",
    );
    // You then deleted it.
    write(&repo, "a.rs", "a\nb\n");
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(plan.commits.len(), 1);
    assert!(plan.commits[0].by.is_none(), "{:?}", plan.commits[0].by);
}

#[test]
fn a_half_done_merge_rebase_cherry_pick_or_revert_is_refused() {
    let f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n")]) else {
        return;
    };
    assert!(git(&repo, &["checkout", "-qb", "other"]));
    write(&repo, "a.rs", "other\n");
    assert!(git(&repo, &["commit", "-qam", "other"]));
    assert!(git(&repo, &["checkout", "-q", "main"]));
    write(&repo, "a.rs", "main\n");
    assert!(git(&repo, &["commit", "-qam", "main"]));
    for (start, abort, what) in [
        (&["merge", "-q", "other"][..], "merge", "a merge"),
        (&["rebase", "-q", "other"][..], "rebase", "a rebase"),
        (
            &["cherry-pick", "other"][..],
            "cherry-pick",
            "a cherry-pick",
        ),
        (&["revert", "--no-edit", "HEAD~1"][..], "revert", "a revert"),
    ] {
        assert!(!git(&repo, start), "{what} went through");
        assert_eq!(planned(&f, &repo).unwrap_err(), Problem::Busy(what));
        assert!(git(&repo, &[abort, "--abort"]));
    }
    assert_eq!(subjects(&repo), ["main", "base"]);
}

#[test]
fn commits_that_would_not_add_up_to_the_working_tree_are_never_made() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n")]) else {
        return;
    };
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a\nb\n");
    let mut plan = planned(&f, &repo).unwrap();
    // A plan whose pieces don't make the file as it is.
    for file in &mut plan.files {
        if let How::Lines { pieces, .. } = &mut file.how {
            pieces[0].new = vec!["not what is there\n".into()];
        }
    }
    assert_eq!(
        commit(&plan, None).unwrap_err(),
        Problem::Changed("a file".into())
    );
    assert_eq!(subjects(&repo), ["base"]);
    assert_eq!(out(&repo, &["status", "--porcelain"]), " M a.rs\n");
}

#[test]
fn the_branch_moves_only_from_where_the_plan_found_it() {
    let f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n")]) else {
        return;
    };
    let head = |repo: &Path| out(repo, &["rev-parse", "HEAD"]).trim().to_string();
    let base = head(&repo);
    write(&repo, "a.rs", "b\n");
    assert!(git(&repo, &["commit", "-qam", "next"]));
    let next = head(&repo);
    let main = "refs/heads/main";
    assert_eq!(land(&repo, main, &base, &base), Err(Problem::Moved));
    assert_eq!(head(&repo), next);
    // A lock on the branch is no one else's commit.
    let lock = repo.join(".git/refs/heads/main.lock");
    fs::write(&lock, "").unwrap();
    let err = land(&repo, main, &base, &next).unwrap_err();
    assert!(matches!(err, Problem::Git(_)), "{err:?}");
    assert_eq!(head(&repo), next);
    fs::remove_file(&lock).unwrap();
    assert_eq!(land(&repo, main, &base, &next), Ok(()));
    assert_eq!(head(&repo), base);
}

#[test]
fn nothing_is_committed_while_another_git_command_holds_the_index() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n")]) else {
        return;
    };
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    let plan = planned(&f, &repo).unwrap();
    let lock = repo.join(".git/index.lock");
    fs::write(&lock, "").unwrap();
    assert_eq!(commit(&plan, None).unwrap_err(), Problem::Locked);
    assert_eq!(subjects(&repo), ["base"]);
    fs::remove_file(&lock).unwrap();
    let made = commit(&plan, None).unwrap();
    assert_eq!((made.commits.len(), made.stale), (1, None));
    assert_eq!(out(&repo, &["status", "--porcelain"]), "");
}

#[test]
fn an_index_that_could_not_follow_the_branch_is_said_and_git_reset_mends_it() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n")]) else {
        return;
    };
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    let plan = planned(&f, &repo).unwrap();
    // Another command takes the index the moment the branch has moved.
    let lock = repo.join(".git/index.lock");
    let hook = repo.join(".git/hooks/reference-transaction");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let body = format!(
        "cat >/dev/null\n[ \"$1\" = committed ] && : > '{}'\nexit 0\n",
        lock.display()
    );
    if !script(&hook, &body) {
        return;
    }
    let made = commit(&plan, None).unwrap();
    assert_eq!(made.commits.len(), 1);
    assert!(made.stale.is_some());
    assert!(made.stale_warning().unwrap().contains("git reset"));
    assert_eq!(subjects(&repo), ["A", "base"]);
    // Until then, Git's index holds the commit before.
    fs::remove_file(&hook).unwrap();
    fs::remove_file(&lock).unwrap();
    assert_eq!(out(&repo, &["status", "--porcelain"]), "MM a.rs\n");
    assert!(git(&repo, &["reset", "-q"]));
    assert_eq!(out(&repo, &["status", "--porcelain"]), "");
}

#[test]
fn each_message_goes_through_the_message_hooks_with_its_own_tree() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n"), ("b.rs", "b\n")]) else {
        return;
    };
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    edit(&mut f, &repo, "bbbb-0002", "b", "b.rs", "b\n", "b2\n");
    // In a folder core.hooksPath names, as a team's setup has them.
    let hooks = f.dir("hooks");
    assert!(git(
        &repo,
        &["config", "core.hooksPath", &hooks.to_string_lossy()]
    ));
    // The way a code review's hook adds its id: from the tree Git's index
    // holds, with none of the variables kennel runs its own Git with.
    let adding = "[ -z \"$GIT_LITERAL_PATHSPECS$GIT_OPTIONAL_LOCKS\" ] || exit 1\n\
        printf '\\n\\n\\nChange-Id: %s\\n\\n' \"$(git write-tree)\" >> \"$1\"\n";
    let preparing =
        "[ \"$2\" = message ] && printf 'T-1 ' | cat - \"$1\" > \"$1.t\" && mv \"$1.t\" \"$1\"\n";
    if !script(&hooks.join("commit-msg"), adding)
        || !script(&hooks.join("prepare-commit-msg"), preparing)
    {
        return;
    }
    let plan = planned(&f, &repo).unwrap();
    if !hook_command(&repo).run {
        // A Git older than 2.36 (Ubuntu 22.04 has 2.34): the plan says so.
        assert_eq!(plan.hooks.skipped, ["prepare-commit-msg", "commit-msg"]);
        return;
    }
    assert_eq!(plan.hooks.run, ["prepare-commit-msg", "commit-msg"]);
    let made = commit(&plan, None).unwrap();
    assert_eq!(made.commits.len(), 2);
    assert_eq!(subjects(&repo), ["T-1 B", "T-1 A", "base"]);
    for sha in &made.commits {
        let tree = out(&repo, &["rev-parse", &format!("{sha}^{{tree}}")]);
        let body = out(&repo, &["log", "-1", "--format=%B", sha]);
        // Git's cleanup took out the blank lines the hook left, as
        // `git commit` does; %B prints the last newline.
        assert!(
            body.ends_with(&format!("\n\nChange-Id: {}\n\n", tree.trim())),
            "{body:?}"
        );
        assert!(!body.contains("\n\n\n"), "{body:?}");
    }
    assert!(!repo.join(".git/kennel-commits.msg").exists());
}

#[test]
fn a_message_hook_that_refuses_or_empties_a_message_commits_nothing() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n"), ("b.rs", "b\n")]) else {
        return;
    };
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    edit(&mut f, &repo, "bbbb-0002", "b", "b.rs", "b\n", "b2\n");
    let hook = repo.join(".git/hooks/commit-msg");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    // Refuses the second message only, after the first went through.
    let refusing = "grep -q '^B' \"$1\" || exit 0\necho 'no ticket in' >&2\necho '  the message' >&2\nexit 1\n";
    if !script(&hook, refusing) || !hook_command(&repo).run {
        return;
    }
    let plan = planned(&f, &repo).unwrap();
    let refused = |commit, by: &str, said: Option<&str>| {
        Err(Problem::Hook(Refused {
            hook: "commit-msg",
            commit,
            by: Some(by.into()),
            said: said.map(String::from),
        }))
    };
    let made = commit(&plan, None);
    assert_eq!(
        made,
        refused(2, "claude bbbb-000", Some("no ticket in the message"))
    );
    // It says which commit, and leaves "nothing was committed" to the
    // heading or the line under it.
    assert_eq!(
        made.unwrap_err().message(),
        "your commit-msg hook refused the message of commit 2 (claude bbbb-000): no ticket in the message"
    );
    assert_eq!(subjects(&repo), ["base"]);
    assert!(script(&hook, ": > \"$1\"\n"));
    let made = commit(&plan, None);
    assert_eq!(made, refused(1, "claude aaaa-000", None));
    assert_eq!(
        made.unwrap_err().message(),
        "your commit-msg hook left the message of commit 1 (claude aaaa-000) empty"
    );
    assert_eq!(subjects(&repo), ["base"]);
    assert_eq!(out(&repo, &["status", "--porcelain"]), " M a.rs\n M b.rs\n");
    assert!(!repo.join(".git/kennel-commits.msg").exists());
}

#[test]
fn the_plan_names_the_hooks_that_run_and_the_ones_that_do_not() {
    let f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n")]) else {
        return;
    };
    let hooks = repo.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    let by_files = HookCommand {
        run: true,
        list: false,
    };
    // What this Git says itself, when it has `git hook list`.
    let by_git = hook_command(&repo);
    let ways: &[HookCommand] = if by_git.list {
        &[by_files, by_git]
    } else {
        &[by_files]
    };
    for &way in ways {
        assert_eq!(hooks_of(&repo, way), Ok(Hooks::default()));
    }
    for name in ["commit-msg", "pre-commit", "post-commit"] {
        if !script(&hooks.join(name), "exit 0\n") {
            return;
        }
    }
    // A sample Git leaves, and one without its exec bit, which Git skips
    // where files have one; Git for Windows runs any file a hook is named.
    fs::write(hooks.join("prepare-commit-msg.sample"), "#!/bin/sh\n").unwrap();
    let unmarked = hooks.join("prepare-commit-msg");
    fs::write(&unmarked, "#!/bin/sh\nexit 1\n").unwrap();
    let run = match crate::platform::runs_as_hook(&unmarked) {
        true => vec!["prepare-commit-msg", "commit-msg"],
        false => vec!["commit-msg"],
    };
    for &way in ways {
        assert_eq!(
            hooks_of(&repo, way),
            Ok(Hooks {
                run: run.clone(),
                skipped: vec!["pre-commit", "post-commit"],
            }),
            "{way:?}"
        );
    }
    // A Git without `git hook` runs none of them.
    let mut found = run.clone();
    found.extend(["pre-commit", "post-commit"]);
    assert_eq!(
        hooks_of(&repo, HookCommand::default()),
        Ok(Hooks {
            run: vec![],
            skipped: found,
        })
    );
    if by_git.list {
        // A hook set in Git's settings, which `git hook run` runs too and
        // no file shows.
        assert!(git(&repo, &["config", "hook.ticket.command", "true"]));
        assert!(git(
            &repo,
            &["config", "hook.ticket.event", "prepare-commit-msg"]
        ));
        assert_eq!(
            hooks_of(&repo, by_git).unwrap().run,
            ["prepare-commit-msg", "commit-msg"]
        );
    }
}

#[test]
fn a_hook_is_found_by_the_second_name_git_tries() {
    let f = Fixture::new();
    let hooks = f.dir("hooks");
    let exe = hooks.join("commit-msg.exe");
    if !script(&exe, "exit 0\n") {
        return;
    }
    let base = hooks.join("commit-msg");
    let runs = crate::platform::runs_as_hook;
    // As Git for Windows looks for it, and as Git elsewhere doesn't.
    assert!(hook_file(&base, ".exe", runs));
    assert!(!hook_file(&base, "", runs));
    assert!(!hook_file(&hooks.join("pre-commit"), ".exe", runs));
    assert!(script(&base, "exit 0\n"));
    assert!(hook_file(&base, "", runs));
}

#[test]
fn only_a_git_whose_usage_says_so_runs_hooks() {
    let none = HookCommand::default();
    // Git 2.34, with no `git hook`, and anything else kennel can't read.
    assert_eq!(
        hook_usage("git: 'hook' is not a git command. See 'git --help'.\n"),
        none
    );
    assert_eq!(hook_usage(""), none);
    // Git 2.36, which can run them, and one that can list them too.
    assert_eq!(
        hook_usage("usage: git hook run [--ignore-missing] <hook-name> [-- <hook-args>]\n"),
        HookCommand {
            run: true,
            list: false
        }
    );
    assert_eq!(
        hook_usage(
            "usage: git hook run [--allow-unknown-hook-name] [--ignore-missing] [--to-stdin=<path>] [(-j|--jobs) <n>]\n       <hook-name> [-- <hook-args>]\n   or: git hook list [--allow-unknown-hook-name] [-z] [--show-scope] <hook-name>\n"
        ),
        HookCommand {
            run: true,
            list: true
        }
    );
}

#[test]
fn messages_are_cleaned_up_as_commit_cleanup_says() {
    assert_eq!(cleanup_of(None), Ok(Cleanup::Whitespace));
    for (setting, cleanup) in [
        ("default", Cleanup::Whitespace),
        ("whitespace", Cleanup::Whitespace),
        ("scissors", Cleanup::Whitespace),
        ("strip", Cleanup::Strip),
        ("verbatim", Cleanup::Verbatim),
    ] {
        assert_eq!(cleanup_of(Some(setting)), Ok(cleanup));
    }
    assert!(cleanup_of(Some("tidy")).is_err());

    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n")]) else {
        return;
    };
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    let plan = planned(&f, &repo).unwrap();
    let typed = ["Mine  \n\n\n# a note\n".to_string()];
    let body = |sha: &str| out(&repo, &["log", "-1", "--format=%B", sha]);
    for (setting, kept) in [
        (None, "Mine\n\n# a note\n\n"),
        (Some("strip"), "Mine\n\n"),
        (Some("verbatim"), "Mine  \n\n\n# a note\n\n"),
    ] {
        if let Some(setting) = setting {
            assert!(git(&repo, &["config", "commit.cleanup", setting]));
        }
        let made = commit(&plan, Some(&typed)).unwrap();
        assert_eq!(body(&made.commits[0]), kept, "{setting:?}");
        assert!(git(&repo, &["reset", "-q", "HEAD~1"]));
    }
    // Only comments, taken out, leave nothing to commit.
    assert!(git(&repo, &["config", "commit.cleanup", "strip"]));
    assert!(matches!(
        commit(&plan, Some(&["# only\n".to_string()])),
        Err(Problem::Git(_))
    ));
    assert!(git(&repo, &["config", "commit.cleanup", "tidy"]));
    assert!(matches!(commit(&plan, Some(&typed)), Err(Problem::Git(_))));
    assert_eq!(subjects(&repo), ["base"]);
}

#[test]
fn a_sign_off_goes_on_each_message_only_when_asked() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n"), ("b.rs", "b\n")]) else {
        return;
    };
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    edit(&mut f, &repo, "bbbb-0002", "b", "b.rs", "b\n", "b2\n");
    // The setting `git format-patch` reads is not one `git commit` reads.
    assert!(git(&repo, &["config", "format.signOff", "true"]));
    let mut plan = planned(&f, &repo).unwrap();
    assert!(!plan.signoff);
    let body = |sha: &str| out(&repo, &["log", "-1", "--format=%B", sha]);
    let made = commit(&plan, None).unwrap();
    assert!(!body(&made.commits[0]).contains("Signed-off-by"));
    assert!(git(&repo, &["reset", "-q", "HEAD~2"]));

    plan = planned(&f, &repo).unwrap();
    plan.signoff = true;
    // The second message you wrote, signed off already.
    let messages = [String::new(), "Mine\n\nSigned-off-by: t <t@t>\n".into()];
    let made = commit(&plan, Some(&messages)).unwrap();
    let first = body(&made.commits[0]);
    assert!(first.starts_with("A\n"), "{first}");
    // %B prints a newline of its own after each message.
    assert!(
        first.ends_with("\n\nSigned-off-by: t <t@t>\n\n"),
        "{first:?}"
    );
    assert_eq!(body(&made.commits[1]), "Mine\n\nSigned-off-by: t <t@t>\n\n");
}

#[test]
fn a_sign_off_joins_the_trailers_a_message_ends_with() {
    let me = "t <t@t>";
    let sob = "Signed-off-by: t <t@t>";
    assert_eq!(signed_off("Subject", me), format!("Subject\n\n{sob}\n"));
    assert_eq!(
        signed_off("Subject\n\nMade in claude session x\n", me),
        format!("Subject\n\nMade in claude session x\n\n{sob}\n")
    );
    // A subject that looks like a trailer is still a subject.
    assert_eq!(signed_off("Fix: it", me), format!("Fix: it\n\n{sob}\n"));
    assert_eq!(
        signed_off("S\n\nBody\n\nChange-Id: I1\nSigned-off-by: o <o@o>\n", me),
        format!("S\n\nBody\n\nChange-Id: I1\nSigned-off-by: o <o@o>\n{sob}\n")
    );
    // Not twice in a row, though again after someone else's.
    assert_eq!(
        signed_off(&format!("S\n\n{sob}\n\n"), me),
        format!("S\n\n{sob}\n")
    );
    assert_eq!(
        signed_off(&format!("S\n\n{sob}\nSigned-off-by: o <o@o>"), me),
        format!("S\n\n{sob}\nSigned-off-by: o <o@o>\n{sob}\n")
    );
    // A wrapped trailer, and a paragraph of prose with one colon.
    assert_eq!(
        signed_off("S\n\nCo-authored-by: a\n  <a@a>", me),
        format!("S\n\nCo-authored-by: a\n  <a@a>\n{sob}\n")
    );
    assert_eq!(
        signed_off("S\n\nThis: is prose\nthat goes on", me),
        format!("S\n\nThis: is prose\nthat goes on\n\n{sob}\n")
    );
}

#[test]
fn commits_are_signed_when_commit_gpgsign_is_set_and_never_made_unsigned() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n")]) else {
        return;
    };
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    let plan = planned(&f, &repo).unwrap();
    let bin = f.dir("bin");
    let failing = bin.join("failing-gpg");
    let signing = bin.join("fake-gpg");
    // What git looks for from gpg: the signature, and SIG_CREATED.
    let sign = "cat >/dev/null\necho >&2\necho '[GNUPG:] SIG_CREATED D 1 8 00 1 X' >&2\n\
                printf -- '-----BEGIN PGP SIGNATURE-----\\n\\nfake\\n-----END PGP SIGNATURE-----\\n'\n";
    if !script(&failing, "cat >/dev/null\nexit 1\n") || !script(&signing, sign) {
        return;
    }
    assert!(git(&repo, &["config", "commit.gpgsign", "true"]));
    let program = |p: &Path| git(&repo, &["config", "gpg.program", &p.to_string_lossy()]);
    assert!(program(&failing));
    assert!(matches!(commit(&plan, None), Err(Problem::Git(_))));
    assert_eq!(subjects(&repo), ["base"]);
    assert!(program(&signing));
    commit(&plan, None).unwrap();
    assert!(
        out(&repo, &["cat-file", "commit", "HEAD"])
            .contains("\ngpgsig -----BEGIN PGP SIGNATURE-----")
    );
}

#[test]
fn binary_big_files_and_moved_submodules_go_whole_into_the_last_commit() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n"), ("big.txt", "small\n")]) else {
        return;
    };
    fs::write(repo.join("pic.bin"), b"a\0b").unwrap();
    // Two repositories inside, committed as submodules.
    for sub in ["sub", "dirty"] {
        let dir = repo.join(sub);
        fs::create_dir_all(&dir).unwrap();
        assert!(git(&dir, &["init", "-q"]));
        write(&dir, "x", "x\n");
        assert!(git(&dir, &["add", "x"]));
        assert!(git(&dir, &["commit", "-qm", "x"]));
    }
    assert!(git(&repo, &["add", "pic.bin", "sub", "dirty"]));
    assert!(git(&repo, &["commit", "-qm", "more"]));

    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    fs::write(repo.join("pic.bin"), b"a\0c").unwrap();
    let big = "a line of text\n".repeat((BIG / 15) + 1);
    write(&repo, "big.txt", &big);
    // One submodule on a new commit, the other changed only inside.
    write(&repo.join("sub"), "x", "y\n");
    assert!(git(&repo.join("sub"), &["commit", "-qam", "y"]));
    write(&repo.join("dirty"), "x", "changed inside\n");
    // A new file a session wrote that isn't text.
    create(&mut f, &repo, "aaaa-0001", "b", "made.bin", "x\0y");

    let plan = planned(&f, &repo).unwrap();
    assert_eq!(plan.left_out, ["made.bin"]);
    assert_eq!(plan.commits.len(), 2);
    let last: Vec<(&str, usize, usize)> = plan.commits[1]
        .files
        .iter()
        .map(|c| (c.path.as_str(), c.added, c.removed))
        .collect();
    assert_eq!(last, [("big.txt", 0, 0), ("pic.bin", 0, 0), ("sub", 0, 0)]);

    let made = commit(&plan, None).unwrap();
    assert_eq!(made.commits.len(), 2);
    assert_eq!(
        out(&repo, &["show", "--format=", "--name-only", "HEAD"]),
        "big.txt\npic.bin\nsub\n"
    );
    assert_eq!(out(&repo, &["show", "HEAD:big.txt"]), big);
    let sub_head = out(&repo.join("sub"), &["rev-parse", "HEAD"]);
    assert!(out(&repo, &["ls-tree", "HEAD", "sub"]).contains(sub_head.trim()));
    assert_eq!(
        out(
            &repo,
            &["status", "--porcelain", "--ignore-submodules=dirty"]
        ),
        "?? made.bin\n"
    );
}

#[test]
fn a_file_turned_into_a_link_goes_whole_into_the_last_commit() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n"), ("l", "x\n")]) else {
        return;
    };
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    fs::remove_file(repo.join("l")).unwrap();
    // Not `ln -s`, which Git Bash on Windows answers with a copy. A Windows
    // that can make the link at all is one Git records links on.
    if crate::platform::make_link(Path::new("a.rs"), &repo.join("l")).is_err() {
        return;
    }
    assert!(git(&repo, &["config", "core.symlinks", "true"]));
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(plan.commits.len(), 2);
    assert_eq!(plan.commits[1].files[0].path, "l");
    commit(&plan, None).unwrap();
    assert!(out(&repo, &["ls-tree", "HEAD", "l"]).starts_with("120000 "));
    assert_eq!(out(&repo, &["status", "--porcelain"]), "");
}

#[test]
fn a_file_that_became_a_folder_and_one_added_with_add_n_are_refused_up_front() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n"), ("d", "x\n")]) else {
        return;
    };
    fs::remove_file(repo.join("d")).unwrap();
    write(&repo, "d/x", "x\n");
    let err = planned(&f, &repo).unwrap_err();
    assert_eq!(err, Problem::Folder("d".into()));
    assert!(err.message().contains("is a folder now"));
    fs::remove_dir_all(repo.join("d")).unwrap();
    assert!(git(&repo, &["checkout", "--", "d"]));

    create(&mut f, &repo, "aaaa-0001", "n", "n.rs", "fn n() {}\n");
    assert!(git(&repo, &["add", "-N", "n.rs"]));
    let err = planned(&f, &repo).unwrap_err();
    assert_eq!(err, Problem::Intended("n.rs".into()));
    assert!(err.message().contains("git reset -- n.rs"));
    assert!(git(&repo, &["reset", "-q", "--", "n.rs"]));
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(plan.commits[0].files[0].path, "n.rs");
}

#[test]
fn your_deletion_never_goes_to_a_session_for_a_line_it_took_out_before_the_last_commit() {
    let mut f = Fixture::new();
    let base = "fn a() {\n    one();\n}\nfn b() {\n    two();\n}\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let v1 = "fn a() {\n    one();\nfn b() {\n    two();\n}\n";
    edit(&mut f, &repo, "aaaa-0001", "tidy", "a.rs", base, v1);
    assert!(git(&repo, &["add", "-A"]));
    dated(&repo, "tidy", f.tick_secs());
    // You then took out the other `}` yourself.
    write(
        &repo,
        "a.rs",
        "fn a() {\n    one();\nfn b() {\n    two();\n",
    );
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(shape(&plan), [(None, vec!["a.rs"])]);
    assert_eq!(plan.commits[0].message, NOBODY);
}

#[test]
fn a_common_line_a_session_took_out_elsewhere_does_not_make_yours_its() {
    let mut f = Fixture::new();
    let base = "fn a() {\n    one();\n}\n\nfn b() {\n    two();\n}\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    // Its `}` and yours, neither committed: which is which can't be told
    // from the text, so neither is the session's.
    let v1 = "fn a() {\n    one();\n\nfn b() {\n    two();\n}\n";
    edit(&mut f, &repo, "aaaa-0001", "merge them", "a.rs", base, v1);
    write(
        &repo,
        "a.rs",
        "fn a() {\n    one();\n\nfn b() {\n    two();\n",
    );
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(shape(&plan), [(None, vec!["a.rs"])]);
}

#[test]
fn a_line_you_put_back_and_committed_is_yours_to_take_out_again() {
    let mut f = Fixture::new();
    let base = "a\ndrop me\nb\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    edit(
        &mut f,
        &repo,
        "aaaa-0001",
        "drop it",
        "a.rs",
        base,
        "a\nb\n",
    );
    assert!(git(&repo, &["add", "-A"]));
    dated(&repo, "dropped", f.tick_secs());
    write(&repo, "a.rs", base);
    assert!(git(&repo, &["add", "-A"]));
    dated(&repo, "back", f.tick_secs());
    write(&repo, "a.rs", "a\nb\n");
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(shape(&plan), [(None, vec!["a.rs"])]);
}

#[test]
fn a_deletion_stays_the_sessions_when_only_other_files_were_committed_since() {
    let mut f = Fixture::new();
    let base = "keep\ndrop me\nkeep too\n";
    let Some(repo) = repo(&f, &[("a.rs", base), ("b.rs", "b\n")]) else {
        return;
    };
    edit(
        &mut f,
        &repo,
        "aaaa-0001",
        "drop it",
        "a.rs",
        base,
        "keep\nkeep too\n",
    );
    write(&repo, "b.rs", "b2\n");
    assert!(git(&repo, &["add", "b.rs"]));
    dated(&repo, "b", f.tick_secs());
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(shape(&plan), [(Some("aaaa-0001"), vec!["a.rs"])]);
}

#[test]
fn your_deletion_beside_a_sessions_insertion_commits_nothing_and_says_where() {
    let mut f = Fixture::new();
    let base = "one\ntwo\nthree\nfour\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let v1 = "one\ntwo\nfrom a\nthree\nfour\n";
    edit(&mut f, &repo, "aaaa-0001", "add a", "a.rs", base, v1);
    // You took out `three`, which Git shows with its line as one change.
    write(&repo, "a.rs", "one\ntwo\nfrom a\nfour\n");
    let err = planned(&f, &repo).unwrap_err();
    let Problem::Tangled(t) = &err else {
        panic!("{err:?}");
    };
    assert_eq!((t[0].path.as_str(), t[0].line), ("a.rs", 3));
    assert_eq!(t[0].authors, ["claude aaaa-000", "no session"]);
    assert_eq!(subjects(&repo), ["base"]);
}

#[test]
fn your_deletion_beside_a_line_a_session_replaced_goes_in_the_last_commit() {
    let mut f = Fixture::new();
    let base = "x\ny\nz\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    edit(
        &mut f,
        &repo,
        "aaaa-0001",
        "change y",
        "a.rs",
        base,
        "x\ny2\nz\n",
    );
    // You took out `x`, next to the session's line.
    write(&repo, "a.rs", "y2\nz\n");
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(
        shape(&plan),
        [(Some("aaaa-0001"), vec!["a.rs"]), (None, vec!["a.rs"])]
    );
    assert_eq!(
        (
            plan.commits[0].files[0].added,
            plan.commits[0].files[0].removed
        ),
        (1, 1)
    );
    assert_eq!(
        (
            plan.commits[1].files[0].added,
            plan.commits[1].files[0].removed
        ),
        (0, 1)
    );
    commit(&plan, None).unwrap();
    assert_eq!(out(&repo, &["show", "HEAD~1:a.rs"]), "x\ny2\nz\n");
    assert_eq!(out(&repo, &["show", "HEAD:a.rs"]), "y2\nz\n");
    assert_eq!(subjects(&repo), [NOBODY, "Change y", "base"]);

    // The same with the line you took out after the session's.
    let mut f = Fixture::new();
    let Some(repo) = self::repo(&f, &[("a.rs", base)]) else {
        return;
    };
    edit(
        &mut f,
        &repo,
        "aaaa-0001",
        "change y",
        "a.rs",
        base,
        "x\ny2\nz\n",
    );
    write(&repo, "a.rs", "x\ny2\n");
    let plan = planned(&f, &repo).unwrap();
    commit(&plan, None).unwrap();
    assert_eq!(out(&repo, &["show", "HEAD~1:a.rs"]), "x\ny2\nz\n");
    assert_eq!(out(&repo, &["show", "HEAD:a.rs"]), "x\ny2\n");
}

#[test]
fn a_line_a_session_took_out_and_put_back_is_yours_to_take_out() {
    let mut f = Fixture::new();
    let base = "alpha\nlonely line\nomega\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let file = repo.join("a.rs");
    let gone = "alpha\nomega\n";
    let s = f.claude(&repo, "aaaa-0001");
    let mut lines = vec![prompt(&mut f, &repo, "tidy")];
    for (n, (old, new)) in [(base, gone), (gone, base)].into_iter().enumerate() {
        let id = format!("aaaa-0001-t{n}");
        lines.push(call(
            &mut f,
            &repo,
            &id,
            "Edit",
            json!({"file_path": file, "old_string": old, "new_string": new}),
        ));
        lines.push(result(&mut f, &id, outcome(&file, old, new), false));
    }
    append(&s, &lines);
    // The session left it as it was; you took it out.
    write(&repo, "a.rs", gone);
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(shape(&plan), [(None, vec!["a.rs"])]);
}

// One session's edits of `name`, one after another, each from the file as
// it was to the next of `versions`.
fn turns(f: &mut Fixture, repo: &Path, id: &str, asked: &str, name: &str, versions: &[&str]) {
    let pairs: Vec<(&str, &str)> = versions.windows(2).map(|w| (w[0], w[1])).collect();
    steps(f, repo, id, asked, name, &pairs);
}

// The same, each edit from the first of a pair to the second: the file may
// have changed by hand between them.
fn steps(f: &mut Fixture, repo: &Path, id: &str, asked: &str, name: &str, pairs: &[(&str, &str)]) {
    let file = repo.join(name);
    let s = f.claude(repo, id);
    let mut lines = vec![prompt(f, repo, asked)];
    for (n, &(old, new)) in pairs.iter().enumerate() {
        let call_id = format!("{id}-t{n}");
        lines.push(call(
            f,
            repo,
            &call_id,
            "Edit",
            json!({"file_path": file, "old_string": old, "new_string": new}),
        ));
        lines.push(result(f, &call_id, outcome(&file, old, new), false));
    }
    append(&s, &lines);
    if let Some((_, new)) = pairs.last() {
        write(repo, name, new);
    }
}

#[test]
fn two_edits_of_neighbouring_lines_go_in_the_sessions_commit() {
    let mut f = Fixture::new();
    let base = "a\nb\nc\nd\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let done = "a\nB\nC\nd\n";
    let versions = [base, "a\nB\nc\nd\n", done];
    turns(&mut f, &repo, "aaaa-0001", "shout", "a.rs", &versions);
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(shape(&plan), [(Some("aaaa-0001"), vec!["a.rs"])]);
    commit(&plan, None).unwrap();
    assert_eq!(out(&repo, &["show", "HEAD:a.rs"]), done);
    assert_eq!(subjects(&repo), ["Shout", "base"]);
}

#[test]
fn a_repeated_line_a_session_changed_twice_goes_in_its_commit() {
    let mut f = Fixture::new();
    let base = "fn a() {\n}\nfn b() {\n}\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let done = "fn a() {\n} // y\nfn b() {\n}\n";
    let versions = [base, "fn a() {\n} // x\nfn b() {\n}\n", done];
    turns(&mut f, &repo, "aaaa-0001", "note a", "a.rs", &versions);
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(shape(&plan), [(Some("aaaa-0001"), vec!["a.rs"])]);
    commit(&plan, None).unwrap();
    assert_eq!(out(&repo, &["show", "HEAD:a.rs"]), done);
}

#[test]
fn your_deletion_of_a_copy_a_session_took_out_before_you_put_it_back_is_not_its() {
    let mut f = Fixture::new();
    let base = "a\n}\nb\n}\nc\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    // The session took out the first `}`, which you put back by hand (an
    // undo in your editor), then put `S` above the second, which you took
    // out by hand.
    let pairs = [(base, "a\nb\n}\nc\n"), (base, "a\n}\nb\nS\n}\nc\n")];
    steps(&mut f, &repo, "aaaa-0001", "add s", "a.rs", &pairs);
    write(&repo, "a.rs", "a\n}\nb\nS\nc\n");
    let err = planned(&f, &repo).unwrap_err();
    let Problem::Tangled(t) = &err else {
        panic!("{err:?}");
    };
    assert_eq!((t[0].path.as_str(), t[0].line), ("a.rs", 4));
    assert_eq!(t[0].authors, ["claude aaaa-000", "no session"]);
    assert_eq!(subjects(&repo), ["base"]);
}

#[test]
fn your_deletion_of_a_copy_beside_a_line_a_session_changed_stays_yours() {
    let mut f = Fixture::new();
    let base = "a\n}\n}\nb\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let mine = "a\n} // s\n}\nb\n";
    turns(&mut f, &repo, "aaaa-0001", "mark", "a.rs", &[base, mine]);
    // You took out the other `}`, so the session took out one of the two.
    write(&repo, "a.rs", "a\n} // s\nb\n");
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(
        shape(&plan),
        [(Some("aaaa-0001"), vec!["a.rs"]), (None, vec!["a.rs"])]
    );
    commit(&plan, None).unwrap();
    assert_eq!(out(&repo, &["show", "HEAD~1:a.rs"]), mine);
}

#[test]
fn your_deletion_of_a_line_a_session_took_out_and_put_back_never_goes_in_its_commit() {
    let mut f = Fixture::new();
    let base = "a\nB\nc\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let versions = [base, "a\nc\n", base, "a\nB\nX\nc\n"];
    turns(&mut f, &repo, "aaaa-0001", "add x", "a.rs", &versions);
    // You took `B` out by hand, so Git sees `B` turned into `X`.
    write(&repo, "a.rs", "a\nX\nc\n");
    let err = planned(&f, &repo).unwrap_err();
    let Problem::Tangled(t) = &err else {
        panic!("{err:?}");
    };
    assert_eq!((t[0].path.as_str(), t[0].line), ("a.rs", 2));
    assert_eq!(t[0].authors, ["claude aaaa-000", "no session"]);
    assert_eq!(subjects(&repo), ["base"]);
}

#[test]
fn a_session_that_took_out_one_of_two_equal_lines_gets_the_change_git_lines_up_on_the_other() {
    let mut f = Fixture::new();
    let base = "a\n}\n}\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let done = "a\nX\n}\n";
    let versions = [base, "a\nX\n}\n}\n", done];
    turns(&mut f, &repo, "aaaa-0001", "add x", "a.rs", &versions);
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(shape(&plan), [(Some("aaaa-0001"), vec!["a.rs"])]);
    commit(&plan, None).unwrap();
    assert_eq!(out(&repo, &["show", "HEAD:a.rs"]), done);
    assert_eq!(subjects(&repo), ["Add x", "base"]);
}

#[test]
fn a_sessions_deletion_of_a_repeated_line_goes_in_its_commit() {
    let mut f = Fixture::new();
    let base = "fn a() {\n    x();\n}\n}\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let done = "fn a() {\n    y();\n}\n";
    let versions = [base, "fn a() {\n    y();\n}\n}\n", done];
    turns(&mut f, &repo, "aaaa-0001", "call y", "a.rs", &versions);
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(shape(&plan), [(Some("aaaa-0001"), vec!["a.rs"])]);
    commit(&plan, None).unwrap();
    assert_eq!(out(&repo, &["show", "HEAD:a.rs"]), done);
    assert_eq!(subjects(&repo), ["Call y", "base"]);
}

#[test]
fn your_deletion_of_a_repeated_line_beside_a_sessions_change_stays_yours() {
    let mut f = Fixture::new();
    let base = "fn a() {\n    x();\n}\n}\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let mine = "fn a() {\n    y();\n}\n}\n";
    turns(&mut f, &repo, "aaaa-0001", "call y", "a.rs", &[base, mine]);
    write(&repo, "a.rs", "fn a() {\n    y();\n}\n");
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(
        shape(&plan),
        [(Some("aaaa-0001"), vec!["a.rs"]), (None, vec!["a.rs"])]
    );
    commit(&plan, None).unwrap();
    assert_eq!(out(&repo, &["show", "HEAD~1:a.rs"]), mine);
}

#[test]
fn a_tangle_names_the_session_that_took_the_line_out() {
    let mut f = Fixture::new();
    let base = "x\ny\nz\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let gone = "x\nz\n";
    edit(&mut f, &repo, "bbbb-0002", "drop y", "a.rs", base, gone);
    edit(
        &mut f,
        &repo,
        "aaaa-0001",
        "add p",
        "a.rs",
        gone,
        "x\nP\nz\n",
    );
    let err = planned(&f, &repo).unwrap_err();
    let Problem::Tangled(t) = &err else {
        panic!("{err:?}");
    };
    assert_eq!((t[0].path.as_str(), t[0].line), ("a.rs", 2));
    assert_eq!(t[0].authors, ["claude aaaa-000", "claude bbbb-000"]);
    assert_eq!(subjects(&repo), ["base"]);
}

// A Codex session whose patch deleted `name`, and the file gone.
fn codex_delete(f: &mut Fixture, repo: &Path, id: &str, asked: &str, name: &str) {
    let file = repo.join(name);
    let abs = file.to_string_lossy().into_owned();
    let lines = [
        json!({"timestamp": f.tick(), "type": "session_meta", "payload": {"id": id, "cwd": repo}}),
        json!({"timestamp": f.tick(), "type": "event_msg", "payload": {"type": "user_message", "message": asked}}),
        json!({"timestamp": f.tick(), "type": "event_msg", "payload": {
            "type": "patch_apply_end", "call_id": format!("{id}-d"), "success": true,
            "changes": {abs: {"type": "delete", "content": ""}},
        }}),
    ];
    append(&f.codex(id), &lines);
    fs::remove_file(file).unwrap();
}

#[test]
fn a_deleted_file_goes_to_the_session_that_deleted_it_until_you_commit_it_again() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n"), ("x.txt", "x\n")]) else {
        return;
    };
    codex_delete(&mut f, &repo, "cccc-0003", "remove x", "x.txt");
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(shape(&plan), [(Some("cccc-0003"), vec!["x.txt"])]);
    assert!(plan.commits[0].message.starts_with("Remove x\n\n"));
    commit(&plan, None).unwrap();
    assert_eq!(out(&repo, &["ls-files"]), "a.rs\n");

    // You brought it back and committed it, then deleted it yourself.
    write(&repo, "x.txt", "x\n");
    assert!(git(&repo, &["add", "-A"]));
    dated(&repo, "x again", f.tick_secs());
    fs::remove_file(repo.join("x.txt")).unwrap();
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(shape(&plan), [(None, vec!["x.txt"])]);
}

#[test]
fn a_read_that_was_stopped_never_makes_a_plan() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n")]) else {
        return;
    };
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    let progress = Progress::default();
    progress.stop();
    let got = plan(&f.roots(), &repo, &Cache::default(), &progress);
    assert_eq!(got.unwrap_err(), Problem::Stopped);
    assert_eq!(subjects(&repo), ["base"]);
}

// A Codex patch whose lines it was sure of aren't in the file, so kennel
// places what it put in by its text alone.
fn codex_patch(f: &mut Fixture, repo: &Path, id: &str, asked: &str, body: &str) {
    let lines = [
        json!({"timestamp": f.tick(), "type": "session_meta", "payload": {"id": id, "cwd": repo}}),
        json!({"timestamp": f.tick(), "type": "event_msg", "payload": {"type": "user_message", "message": asked}}),
        json!({"timestamp": f.tick(), "type": "response_item", "payload": {
            "type": "custom_tool_call", "status": "completed", "call_id": format!("{id}-p"),
            "name": "apply_patch", "input": format!("*** Begin Patch\n{body}\n*** End Patch"),
        }}),
        json!({"timestamp": f.tick(), "type": "response_item", "payload": {
            "type": "custom_tool_call_output", "call_id": format!("{id}-p"),
            "output": json!({"output": "Success. Updated the following files:\nM a.rs\n",
                             "metadata": {"exit_code": 0}}).to_string(),
        }}),
    ];
    append(&f.codex(id), &lines);
}

#[test]
fn a_line_two_sessions_wrote_goes_with_the_lines_around_it() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "top\nend\n")]) else {
        return;
    };
    codex_patch(
        &mut f,
        &repo,
        "cccc-0001",
        "add a",
        "*** Update File: a.rs\n@@\n-gone_a\n+shared_call();\n+from_a();",
    );
    codex_patch(
        &mut f,
        &repo,
        "dddd-0002",
        "add b",
        "*** Update File: a.rs\n@@\n-gone_b\n+shared_call();\n+from_b();",
    );
    write(
        &repo,
        "a.rs",
        "top\nshared_call();\nfrom_a();\nfrom_b();\nend\n",
    );
    let index = Index::build(&f.roots(), &repo, &Cache::default());
    let lines = lines_of(
        &index,
        &repo.join("a.rs"),
        "top\nshared_call();\nfrom_a();\nfrom_b();\nend\n",
    );
    assert_eq!(lines[1], Line::Shared, "{lines:?}");
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(
        shape(&plan),
        [
            (Some("cccc-0001"), vec!["a.rs"]),
            (Some("dddd-0002"), vec!["a.rs"])
        ]
    );
    commit(&plan, None).unwrap();
    assert_eq!(
        out(&repo, &["show", "HEAD~1:a.rs"]),
        "top\nshared_call();\nfrom_a();\nend\n"
    );
}

#[test]
fn a_file_git_filters_goes_whole_and_is_never_run_through_its_filter() {
    let mut f = Fixture::new();
    let Some(repo) = repo(
        &f,
        &[
            (".gitattributes", "*.bin filter=lfs\n"),
            ("a.bin", "pointer\n"),
            ("a.rs", "a\n"),
        ],
    ) else {
        return;
    };
    // A smudge that would leave a mark if the plan ran it.
    let mark = f.dir("filter").join("ran");
    let smudge = format!("sh -c 'touch {}; cat'", mark.display());
    assert!(git(&repo, &["config", "filter.lfs.smudge", &smudge]));
    edit(&mut f, &repo, "aaaa-0001", "a", "a.rs", "a\n", "a2\n");
    write(&repo, "a.bin", "pointer2\n");
    let plan = planned(&f, &repo).unwrap();
    assert!(!mark.exists());
    assert_eq!(
        shape(&plan),
        [(Some("aaaa-0001"), vec!["a.rs"]), (None, vec!["a.bin"])]
    );
}

#[test]
fn what_a_session_took_out_in_another_worktree_is_not_its_here() {
    let mut f = Fixture::new();
    let base = "a\ndrop me\nb\n";
    let Some(repo) = repo(&f, &[("a.rs", base)]) else {
        return;
    };
    let wt = repo.parent().unwrap().join("app-wt");
    assert!(git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "other",
            &wt.to_string_lossy()
        ]
    ));
    let wt = crate::platform::canonical(&wt);
    edit(&mut f, &wt, "aaaa-0001", "drop it", "a.rs", base, "a\nb\n");
    // You took the same line out here.
    write(&repo, "a.rs", "a\nb\n");
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(shape(&plan), [(None, vec!["a.rs"])]);
    // In its own worktree it is the session's.
    let plan = planned(&f, &wt).unwrap();
    assert_eq!(shape(&plan), [(Some("aaaa-0001"), vec!["a.rs"])]);
}

#[test]
fn thousands_of_changed_files_are_asked_about_without_git_and_kennel_waiting_on_each_other() {
    let f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n")]) else {
        return;
    };
    // Far more than a pipe holds, both ways: git answers each path as it
    // reads it, so kennel has to read while it writes.
    let names: Vec<String> = (0..20_000)
        .map(|i| format!("src/components/widgets/file{i:05}.tsx"))
        .collect();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let paths: Vec<&str> = names.iter().map(String::as_str).collect();
        let _ = tx.send(filtered(&repo, &paths).map(|f| f.len()));
    });
    let found = rx.recv_timeout(Duration::from_secs(60)).expect("git hung");
    assert_eq!(found.unwrap(), 0);
}

// `n` lines that repeat, so none anchors a diff, with a line near each end
// as given.
fn repeating(n: usize, top: &str, end: &str) -> Vec<String> {
    let mut lines: Vec<String> = (0..n).map(|k| format!("x{}", k % 50)).collect();
    lines[10] = top.to_string();
    lines[n - 10] = end.to_string();
    lines
}

fn joined(lines: &[String]) -> String {
    lines.iter().map(|l| format!("{l}\n")).collect()
}

// What each commit of a plan adds, by session id.
fn added(plan: &Plan) -> Vec<(Option<&str>, usize)> {
    (plan.commits.iter())
        .map(|c| {
            (
                c.by.as_ref().map(|b| b.session.id.as_str()),
                c.files.iter().map(|f| f.added).sum(),
            )
        })
        .collect()
}

#[test]
fn lines_a_diff_out_of_time_couldnt_place_are_never_committed_as_no_sessions() {
    let mut f = Fixture::new();
    let Some(repo) = repo(&f, &[("a.rs", "a\n")]) else {
        return;
    };
    // A session writes a long file whose lines repeat, and you change it
    // in five places far apart by hand.
    let v1 = repeating(1_900, "only top", "only end");
    create(
        &mut f,
        &repo,
        "aaaa-0001",
        "write it",
        "big.txt",
        &joined(&v1),
    );
    let n = v1.len();
    let mut v2 = repeating(n, "my top", "my end");
    v2.insert(n / 3, "mine a".to_string());
    v2.insert(2 * n / 3, "mine b".to_string());
    v2.remove(n / 2);
    v2[n / 4] = "mine c".to_string();
    write(&repo, "big.txt", &joined(&v2));
    let plan = planned(&f, &repo).unwrap();
    assert_eq!(added(&plan), [(Some("aaaa-0001"), n - 4), (None, 5)]);
    // With no time for a diff, kennel can't tell who wrote the lines it
    // couldn't place: it commits nothing rather than call them yours (320
    // of them were) or the session's, and says why.
    crate::edits::tests::OUT_OF_TIME.with(|t| t.set(true));
    let late = planned(&f, &repo);
    crate::edits::tests::OUT_OF_TIME.with(|t| t.set(false));
    let Err(Problem::Unplaced(places)) = &late else {
        panic!("{:?}", late.as_ref().map(added));
    };
    assert_eq!(places, &["big.txt:1"]);
    assert!(
        late.unwrap_err()
            .message()
            .contains("couldn't tell who wrote")
    );
}
