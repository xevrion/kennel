// The Windows installer (site/public/install.ps1), read as text: no
// PowerShell runs here, so these check the order its steps come in.
// The release workflow runs it for real on Windows.

use std::fs;
use std::path::Path;

fn script() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../site/public/install.ps1");
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

// The first line holding `needle`, as an index into the script's lines.
fn line_of(lines: &[&str], needle: &str) -> usize {
    lines
        .iter()
        .position(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("install.ps1 has no line with {needle:?}"))
}

#[test]
fn the_old_copy_is_deleted_only_once_the_new_one_is_in_place() {
    let text = script();
    let lines: Vec<&str> = text.lines().collect();
    let aside = line_of(
        &lines,
        "Rename-Item -Path $dir -NewName (Split-Path $old -Leaf)",
    );
    let swap = line_of(&lines, r#"Move-Item "$tmp\app" $dir"#);
    let gone = line_of(&lines, "Remove-Item -Recurse -Force $old");
    assert!(
        aside < swap,
        "the old copy is renamed aside before the move"
    );
    assert!(swap < gone, "the old copy is deleted after the move");
    for line in &lines[..swap] {
        assert!(
            !(line.contains("Remove-Item") && line.contains("$dir")),
            "nothing deletes the install before the new one is moved in: {line}"
        );
    }
}

#[test]
fn a_move_that_fails_puts_the_old_copy_back() {
    let text = script();
    let lines: Vec<&str> = text.lines().collect();
    let swap = line_of(&lines, r#"Move-Item "$tmp\app" $dir"#);
    let gone = line_of(&lines, "Remove-Item -Recurse -Force $old");
    let catch = swap
        + lines[swap..]
            .iter()
            .position(|l| l.contains("catch"))
            .unwrap();
    let back = line_of(&lines, "Rename-Item -Path $old -NewName");
    assert!(
        catch < back && back < gone,
        "the catch after the move renames the old copy back"
    );
    assert!(lines[back..gone].iter().any(|l| l.contains("untouched")));
    // When the half-made copy can't be cleared, the rename back fails too,
    // and the message says where the old copy is.
    assert!(lines[catch + 1..back].iter().any(|l| l.contains("try")));
    assert!(
        lines[back..gone]
            .iter()
            .any(|l| l.contains("Your old Kennel is at $old"))
    );
}

#[test]
fn a_half_made_copy_in_place_of_the_install_does_not_sweep_the_old_one() {
    let text = script();
    let lines: Vec<&str> = text.lines().collect();
    let sweep = line_of(&lines, r#"-Filter "kennel.old-*""#);
    let check = line_of(&lines, "-not (Test-Whole)");
    let half = line_of(&lines, r#"Rename-Item -Path $dir -NewName ("kennel.half-""#);
    let back = line_of(&lines, "Rename-Item -Path $aside[0].FullName");
    let swap = line_of(&lines, r#"Move-Item "$tmp\app" $dir"#);
    assert!(sweep < check && check < half && half < back && back < swap);
    // A failed rename back says where the old copy is, not a raw error.
    assert!(lines[back - 1].contains("try"));
    assert!(lines[back..swap].iter().any(|l| l.contains("Fail")));
}

#[test]
fn a_whole_install_is_more_than_the_exe() {
    // A cleanup that couldn't delete the exe, still being scanned, leaves it
    // alone in the folder, and that must not count as a working install.
    let text = script();
    let lines: Vec<&str> = text.lines().collect();
    let whole = line_of(&lines, "function Test-Whole");
    let end = whole + lines[whole..].iter().position(|l| *l == "}").unwrap();
    let body = &lines[whole..end];
    for file in ["kennel-desktop.exe", "conpty.dll", r"x64\OpenConsole.exe"] {
        assert!(
            body.iter()
                .any(|l| l.contains("Test-Path") && l.contains(file)),
            "Test-Whole checks {file}"
        );
    }
}

#[test]
fn nothing_is_deleted_before_the_new_copy_is_moved_in() {
    let text = script();
    let lines: Vec<&str> = text.lines().collect();
    let swap = line_of(&lines, r#"Move-Item "$tmp\app" $dir"#);
    for line in &lines[..swap] {
        assert!(
            !line.contains("Remove-Item"),
            "a spare old copy may be the only good one until the move: {line}"
        );
    }
}

#[test]
fn spare_and_half_made_copies_go_once_the_new_one_is_in_place() {
    let text = script();
    let lines: Vec<&str> = text.lines().collect();
    let gone = line_of(&lines, "Remove-Item -Recurse -Force $old");
    for filter in [r#"-Filter "kennel.old-*""#, r#"-Filter "kennel.half-*""#] {
        let at = gone
            + lines[gone..]
                .iter()
                .position(|l| l.contains(filter))
                .unwrap_or_else(|| panic!("no sweep of {filter} after the move"));
        assert!(
            lines[at..=at + 1].iter().any(|l| l.contains("Remove-Item")),
            "{filter} is deleted after the move"
        );
    }
}

#[test]
fn an_old_copy_left_aside_by_a_stopped_run_is_brought_back_or_swept() {
    let text = script();
    let lines: Vec<&str> = text.lines().collect();
    let sweep = line_of(&lines, r#"-Filter "kennel.old-*""#);
    // The first download, not Get-Status's body, which is only defined above.
    let download = line_of(&lines, r#""$base/SHA256SUMS""#);
    assert!(sweep < download, "leftovers are dealt with first");
    assert!(
        lines[sweep..download]
            .iter()
            .any(|l| l.contains("Rename-Item"))
    );
}

#[test]
fn a_console_host_still_running_from_the_install_stops_it() {
    let text = script();
    let lines: Vec<&str> = text.lines().collect();
    let console = line_of(&lines, r#"Get-Process -Name "OpenConsole""#);
    let swap = line_of(&lines, r#"Move-Item "$tmp\app" $dir"#);
    assert!(console < swap);
}
