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
    let aside = line_of(&lines, "Rename-Item -Path $dir -NewName");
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
}

#[test]
fn an_old_copy_left_aside_by_a_stopped_run_is_brought_back_or_swept() {
    let text = script();
    let lines: Vec<&str> = text.lines().collect();
    let sweep = line_of(&lines, r#"-Filter "kennel.old-*""#);
    let download = line_of(&lines, "Invoke-WebRequest");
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
