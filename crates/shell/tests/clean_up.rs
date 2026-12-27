//! What a program that removes BarDeck asks it to do first: `--clean-up`.
use std::path::{Path, PathBuf};
use std::process::Command;

/// Its own data folder and Claude Code settings; nothing of the user's is touched.
fn place(name: &str, settings: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bardeck-clean-up-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"), settings).unwrap();
    dir
}
fn clean_up(dir: &Path) -> String {
    let done = Command::new(env!("CARGO_BIN_EXE_bardeck")).arg("--clean-up").env("CLAUDE_CONFIG_DIR", dir).env("BARDECK_HOME", dir).env("BARDECK_TEST", "1").status().unwrap();
    assert!(done.success(), "{done}");
    let text = std::fs::read_to_string(dir.join("settings.json")).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    text
}
const OURS: &str = r#"{"model":"x","statusLine":{"type":"command","command":"C:/a/bardeck.exe --claude-statusline"}}"#;

#[test]
fn claude_code_no_longer_calls_it() {
    let after = clean_up(&place("none", OURS));
    assert!(!after.contains("statusLine") && after.contains("model"), "{after}");
}

#[test]
fn the_earlier_status_line_comes_back() {
    let dir = place("earlier", OURS);
    std::fs::write(dir.join("claude-line.txt"), "mine --line").unwrap();
    let after = clean_up(&dir);
    assert!(after.contains("mine --line") && !after.contains("bardeck"), "{after}");
}

#[test]
fn another_status_line_stays() {
    let theirs = r#"{"statusLine":{"type":"command","command":"other"}}"#;
    assert_eq!(clean_up(&place("other", theirs)), theirs);
}
