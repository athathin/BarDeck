//! A line as it is typed into Win+R: which part is the program, and which is for it.

/// How many lines are remembered.
const KEPT: usize = 20;

/// `exists`: is this the path of a file or folder? Names with spaces are often typed without quotes.
pub fn split(line: &str, exists: impl Fn(&str) -> bool) -> (String, String) {
    let line = line.trim();
    if let Some((target, rest)) = line.strip_prefix('"').and_then(|l| l.split_once('"')) {
        return (target.into(), rest.trim().into());
    }
    let whole = line.trim_matches('"');
    if exists(whole) {
        return (whole.into(), String::new());
    }
    let ends: Vec<usize> = line.match_indices(' ').map(|m| m.0).collect();
    let path = line.contains(['\\', '/']);
    let long = ends.iter().rev().find(|i| path && (exists(&line[..**i]) || exists(&format!("{}.exe", &line[..**i]))));
    match long.or(ends.first()) {
        Some(i) => (line[..*i].into(), line[*i..].trim().into()),
        None => (whole.into(), String::new()),
    }
}
/// The last one comes first, and each is there once.
pub fn remember(all: &mut Vec<String>, line: &str) {
    all.retain(|l| !l.eq_ignore_ascii_case(line));
    all.insert(0, line.into());
    all.truncate(KEPT);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn programs_and_what_is_for_them() {
        let disk = [r"C:\Program Files\App\app.exe", r"C:\My files", r"C:\My"];
        let is = |line: &str, target: &str, rest: &str| assert_eq!(split(line, |p| disk.contains(&p)), (target.to_string(), rest.to_string()), "{line}");
        is("  notepad ", "notepad", "");
        is("cmd /k echo hi", "cmd", "/k echo hi");
        is(r#""C:\Program Files\App\app.exe" -a "b c""#, r"C:\Program Files\App\app.exe", r#"-a "b c""#);
        is(r"C:\Program Files\App\app.exe -a", r"C:\Program Files\App\app.exe", "-a");
        is(r"C:\Program Files\App\app /s", r"C:\Program Files\App\app", "/s");
        is(r"C:\My files", r"C:\My files", "");
        is("ms-settings:display", "ms-settings:display", "");
        is(r"\\server\share", r"\\server\share", "");
        is(r#""notepad"#, "notepad", "");
        is("", "", "");
    }
    #[test]
    fn remembered_once() {
        let mut all = vec![];
        for l in ["cmd", "notepad", "CMD"] {
            remember(&mut all, l);
        }
        assert_eq!(all, ["CMD", "notepad"]);
    }
}
