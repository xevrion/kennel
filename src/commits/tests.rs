// Real git in throwaway repositories, with Claude sessions written by hand
// in a fake home (the fixture in edits.rs's tests).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;

use super::*;
use crate::edits::tests::{Fixture, append, call, created, git, outcome, prompt, result};

// A repository in the fixture's home with `files` committed, or None when
// there is no git to run.
fn repo(f: &Fixture, files: &[(&str, &str)]) -> Option<PathBuf> {
    let repo = f.dir("app").canonicalize().unwrap();
    if !git(&repo, &["init", "-q"]) {
        return None;
    }
    for (k, v) in [
        ("user.name", "t"),
        ("user.email", "t@t"),
        ("commit.gpgsign", "false"),
    ] {
        assert!(git(&repo, &["config", k, v]));
    }
    for (name, text) in files {
        write(&repo, name, text);
    }
    assert!(git(&repo, &["add", "-A"]));
    assert!(git(&repo, &["commit", "-qm", "base"]));
    Some(repo)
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
    if !sh(&repo, "ln", &["-s", "a.rs", "l"]) {
        return;
    }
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
