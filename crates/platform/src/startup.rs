//! The programs that start with Windows, and whether they may. As in Task Manager nothing is removed: Windows keeps a list
//! next to them of those that were switched off.
use crate::util::*;
use crate::{apps, wins};
use smooth_core::removal::split;
use std::path::{Path, PathBuf};
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// What Windows knows it by, in the part of the list it belongs to.
    key: String,
    part: &'static str,
    /// It starts for everybody who uses the computer, and only an administrator can change that.
    pub shared: bool,
    pub name: String,
    pub on: bool,
}

/// Those that were switched off have an odd number in front.
fn allowed(mark: Option<Vec<u8>>) -> bool {
    mark.and_then(|b| b.first().copied()).is_none_or(|b| b & 1 == 0)
}
fn mark(on: bool, when: i64) -> [u8; 12] {
    let mut b = [0; 12];
    b[0] = if on { 2 } else { 3 };
    if !on {
        // Since when, the way Windows counts.
        b[4..].copy_from_slice(&((when + 11_644_473_600) as u64 * 10_000_000).to_le_bytes());
    }
    b
}
fn root(shared: bool) -> HKEY {
    if shared {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    }
}
fn list(part: &str) -> String {
    format!(r"{APPROVED}\{part}")
}

/// All but what belongs to Windows and Dawnbar itself, by name. Reads files, so it needs a thread.
pub fn all() -> Vec<Entry> {
    let windows = explorer().trim_end_matches("explorer.exe").to_lowercase();
    let mut out = vec![];
    let mut add = |key: String, part, shared, program: &str| {
        if key == smooth_core::APP || program.to_lowercase().starts_with(&windows) {
            return;
        }
        let name = if Path::new(program).is_file() { wins::describe(program) } else { file_stem(&key) };
        let on = allowed(reg_bytes(root(shared), &list(part), &key));
        out.push(Entry { name: if name.trim().is_empty() { key.clone() } else { name.trim().into() }, key, part, shared, on });
    };
    for (path, part, shared) in [(RUN, "Run", false), (RUN, "Run", true), (RUN32, "Run32", true)] {
        for name in reg_names(root(shared), path) {
            let command = reg_text(root(shared), path, &name).unwrap_or_default();
            // A name that is still there without a command starts nothing.
            if !command.trim().is_empty() {
                add(name, part, shared, &split(&command, |p| Path::new(p).is_file()).0);
            }
        }
    }
    for (var, shared) in [("APPDATA", false), ("ProgramData", true)] {
        let Some(dir) = std::env::var_os(var).map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs\Startup")) else { continue };
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let (name, path) = (f.file_name().to_string_lossy().into_owned(), f.path().to_string_lossy().into_owned());
            if f.path().is_file() && !name.eq_ignore_ascii_case("desktop.ini") {
                let program = apps::shortcut(&path).program;
                add(name, "StartupFolder", shared, &program);
            }
        }
    }
    out.sort_by_key(|e| (e.shared, e.name.to_lowercase()));
    out
}
/// Let it start with Windows, or keep it from that. It stays on the list either way.
pub fn set(e: &Entry, on: bool) -> crate::Result<()> {
    reg_set_bytes(root(e.shared), &list(e.part), &e.key, &mark(on, now()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marks_are_those_of_windows() {
        assert!(allowed(None) && allowed(Some(vec![])) && allowed(Some(vec![2, 0, 0])) && allowed(Some(vec![6])));
        assert!(!allowed(Some(vec![3, 0, 0])) && !allowed(Some(vec![7])));
        assert!(allowed(Some(mark(true, 5).into())) && !allowed(Some(mark(false, 5).into())));
        assert_eq!(mark(true, 5)[1..], [0; 11]);
        assert_eq!(u64::from_le_bytes(mark(false, 0)[4..].try_into().unwrap()), 116_444_736_000_000_000);
    }
    #[test]
    fn what_starts_with_windows_can_be_read() {
        let all = all();
        assert!(all.iter().all(|e| !e.name.is_empty() && e.key != smooth_core::APP), "{all:?}");
    }
    #[test]
    fn one_is_switched_off_and_on_again() {
        // A name nobody has. The list may hold more than what is there.
        let e = Entry { key: format!("smooth-test-{}", std::process::id()), part: "Run", shared: false, name: "Test".into(), on: true };
        let read = || allowed(reg_bytes(HKEY_CURRENT_USER, &list(e.part), &e.key));
        set(&e, false).unwrap();
        let off = read();
        set(&e, true).unwrap();
        let on = read();
        reg_delete(HKEY_CURRENT_USER, &list(e.part), &e.key);
        assert_eq!((off, on), (false, true));
    }
}
