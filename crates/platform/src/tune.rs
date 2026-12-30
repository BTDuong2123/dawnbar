//! Making room for what matters: closing programs, letting others step back, and clearing away old files.
use crate::util::*;
use crate::wins;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::RestartManager::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Whether a program can be closed or made to step back at all: nothing that belongs to Windows, and not ourselves.
pub fn may(program: &str) -> bool {
    let windows = explorer().trim_end_matches("explorer.exe").to_lowercase();
    let own = std::env::current_exe().unwrap_or_default();
    let p = program.to_lowercase();
    p.contains('\\') && !p.starts_with(&windows) && p != own.to_string_lossy().to_lowercase()
}

/// The processes of a program, by its full path.
fn processes(program: &str) -> Vec<u32> {
    let name = Path::new(program).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut out = vec![];
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(s, &mut e).is_ok();
        while more {
            // Asking for the path is slow, so only those with the right name are asked.
            if text(&e.szExeFile).eq_ignore_ascii_case(&name) && process_path(e.th32ProcessID).is_some_and(|p| p.eq_ignore_ascii_case(program)) {
                out.push(e.th32ProcessID);
            }
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    out
}
pub fn running(program: &str) -> bool {
    !processes(program).is_empty()
}

/// Whether one of these processes has a window that can be seen, also a minimised one.
fn seen(pids: &[u32]) -> bool {
    unsafe extern "system" fn look(w: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let (pids, found) = &mut *(l.0 as *mut (&[u32], bool));
            let (mut r, mut cloaked) = (RECT::default(), 0u32);
            let _ = DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
            let there = IsWindowVisible(w).as_bool() && cloaked == 0 && GetWindowRect(w, &mut r).is_ok() && r.right > r.left && r.bottom > r.top;
            *found |= there && pids.contains(&wins::pid(w));
            (!*found).into()
        }
    }
    let mut state = (pids, false);
    unsafe {
        let _ = EnumWindows(Some(look), LPARAM(&mut state as *mut _ as isize));
    }
    state.1
}

/// Close programs the way their own button does. Many only hide next to the clock then, and keep all their memory: once none of
/// their windows is left they are asked to end, as before an update. Whoever still asks about something unsaved is left alone.
/// Takes a while.
pub fn put_away(windows: &[isize], mut programs: Vec<String>) {
    programs.retain(|p| may(p));
    windows.iter().for_each(|w| wins::close(*w));
    for _ in 0..60 {
        std::thread::sleep(Duration::from_secs(1));
        programs.retain(|p| {
            let pids = processes(p);
            if pids.is_empty() {
                return false;
            }
            if seen(&pids) {
                return true;
            }
            ask_to_end(&pids);
            false
        });
        if programs.is_empty() {
            return;
        }
    }
}
/// Never by force: a program that does not want to stays.
fn ask_to_end(pids: &[u32]) -> bool {
    let all: Vec<RM_UNIQUE_PROCESS> = pids.iter().filter_map(|p| Some(RM_UNIQUE_PROCESS { dwProcessId: *p, ProcessStartTime: began(*p)? })).collect();
    unsafe {
        let (mut session, mut key) = (0, [0u16; 64]);
        if all.is_empty() || RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())).is_err() {
            return false;
        }
        let done = RmRegisterResources(session, None, Some(&all), None).is_ok() && RmShutdown(session, 0, None).is_ok();
        let _ = RmEndSession(session);
        done
    }
}
fn began(pid: u32) -> Option<FILETIME> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut from, mut a, mut b, mut c) = Default::default();
        let r = GetProcessTimes(p, &mut from, &mut a, &mut b, &mut c);
        let _ = CloseHandle(p);
        r.ok().map(|()| from)
    }
}

static TURN: AtomicU64 = AtomicU64::new(0);
/// Let programs step back, or come forward again. What they start later is like them. Only the last call counts, so that a
/// quick change of windows leaves nobody behind. Needs a thread.
pub fn step_back(plan: &[(String, bool)], turn: u64) {
    static BUSY: Mutex<()> = Mutex::new(());
    let _one = BUSY.lock();
    for (program, back) in plan {
        if TURN.load(SeqCst) != turn {
            return;
        }
        if may(program) {
            processes(program).into_iter().for_each(|p| hold_back(p, *back));
        }
    }
}
pub fn next_turn() -> u64 {
    TURN.fetch_add(1, SeqCst) + 1
}
fn hold_back(pid: u32, back: bool) {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return };
        // One that a program has set for itself stays, higher or lower.
        let (from, to) = if back { (NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS) } else { (BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS) };
        if GetPriorityClass(p) == from.0 && SetPriorityClass(p, to).is_ok() {
            // Windows 11 also moves it to the slower cores. Without a mask Windows decides by itself again.
            let mask = if back { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 };
            let how = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: mask, StateMask: mask };
            let _ = SetProcessInformation(p, ProcessPowerThrottling, &how as *const _ as _, size_of_val(&how) as u32);
        }
        let _ = CloseHandle(p);
    }
}

/// What could be cleared away, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spare {
    pub temp: u64,
    pub bin: u64,
}
/// Files that nobody has touched for so long are not needed for something that is going on.
const OLD: Duration = Duration::from_secs(7 * 86_400);

/// The folder for temporary files, if it really is one: whoever points the variable elsewhere does not lose what is there.
fn temp() -> Option<PathBuf> {
    Some(std::env::temp_dir()).filter(|d| is_temp(d) && d.is_dir())
}
fn is_temp(d: &Path) -> bool {
    let name = d.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    d.is_absolute() && ["temp", "tmp"].contains(&name.as_str())
}
/// Looks through many files, so it needs a thread.
pub fn spare() -> Spare {
    let mut bin = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    let bin = unsafe { SHQueryRecycleBinW(None, &mut bin) }.map_or(0, |()| bin.i64Size.max(0) as u64);
    Spare { temp: temp().zip(SystemTime::now().checked_sub(OLD)).map_or(0, |(d, before)| old_files(&d, before, false, 0)), bin }
}
/// Deletes the old temporary files for good. Those in use stay. Returns how many bytes are free now.
pub fn clear_temp() -> u64 {
    temp().zip(SystemTime::now().checked_sub(OLD)).map_or(0, |(d, before)| old_files(&d, before, true, 0))
}
fn old_files(dir: &Path, before: SystemTime, delete: bool, depth: u32) -> u64 {
    const REPARSE: u32 = 0x400;
    let mut sum = 0;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        // About the entry itself, not about what a link leads to: that may be anywhere.
        let Ok(m) = e.metadata() else { continue };
        let old = [m.modified(), m.created()].into_iter().all(|t| t.is_ok_and(|t| t < before));
        if m.file_attributes() & REPARSE != 0 || depth > 40 {
            continue;
        }
        if m.is_dir() {
            sum += old_files(&e.path(), before, delete, depth + 1);
            if delete && old {
                // Goes only when nothing is left in it.
                let _ = std::fs::remove_dir(e.path());
            }
        } else if old && (!delete || std::fs::remove_file(e.path()).is_ok()) {
            sum += m.len();
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neither_windows_nor_smooth_is_closed() {
        assert!(may(r"C:\Apps\mail.exe"));
        let own = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        for no in [explorer(), system("notepad.exe"), own, String::new(), "mail.exe".into()] {
            assert!(!may(&no), "{no}");
        }
    }
    #[test]
    fn only_a_folder_for_temporary_files_is_cleared() {
        assert!(is_temp(Path::new(r"C:\Users\a\AppData\Local\Temp")) && is_temp(Path::new(r"D:\tmp\")));
        assert!(![r"C:\", r"C:\Users\a\Documents", "Temp", ""].iter().any(|d| is_temp(Path::new(d))));
    }
    #[test]
    fn only_old_files_go_and_links_are_not_followed() {
        let base = std::env::temp_dir().join(format!("smooth-old-{}", std::process::id()));
        let (kept, dir) = (base.join("elsewhere"), base.join("temp"));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::create_dir_all(&kept).unwrap();
        let long_ago = SystemTime::now() - Duration::from_secs(30 * 86_400);
        let write = |p: PathBuf, old: bool| {
            use std::os::windows::fs::FileTimesExt;
            std::fs::write(&p, "12345").unwrap();
            if old {
                let times = std::fs::FileTimes::new().set_modified(long_ago).set_created(long_ago);
                std::fs::File::options().write(true).open(&p).unwrap().set_times(times).unwrap();
            }
        };
        write(dir.join("old.tmp"), true);
        write(dir.join("new.tmp"), false);
        write(dir.join(r"sub\old.tmp"), true);
        write(kept.join("old.txt"), true);
        // A junction needs no rights, unlike a link.
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(dir.join("link")).arg(&kept).output().unwrap();
        assert!(made.status.success());
        let before = SystemTime::now() - OLD;
        assert_eq!((old_files(&dir, before, false, 0), old_files(&dir, before, true, 0), old_files(&dir, before, false, 0)), (10, 10, 0));
        assert!(dir.join("new.tmp").exists() && kept.join("old.txt").exists() && !dir.join("old.tmp").exists());
        std::fs::remove_dir(dir.join("link")).unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn a_program_steps_back_and_comes_forward_again() {
        // A copy of a small program of Windows under a name of its own: those of Windows are left alone.
        let dir = std::env::temp_dir().join(format!("smooth-back-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("dawnbar-back.exe");
        std::fs::copy(system("ping.exe"), &exe).unwrap();
        let mut child = std::process::Command::new(&exe).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let name = exe.to_string_lossy().into_owned();
        let class = |pid| unsafe {
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).unwrap();
            let c = GetPriorityClass(p);
            let _ = CloseHandle(p);
            c
        };
        let there = running(&name);
        let at: Vec<u32> = [true, false]
            .map(|back| {
                step_back(&[(name.clone(), back)], next_turn());
                class(child.id())
            })
            .into();
        let _ = (child.kill(), child.wait());
        let gone = !running(&name);
        let _ = std::fs::remove_dir_all(dir);
        assert!(there && gone);
        assert_eq!(at, [BELOW_NORMAL_PRIORITY_CLASS.0, NORMAL_PRIORITY_CLASS.0]);
    }
    /// With the path of a program that is running in `DAWNBAR_PUT_AWAY`.
    #[test]
    #[ignore = "closes a program"]
    fn a_program_is_put_away_by_hand() {
        let program = std::env::var("DAWNBAR_PUT_AWAY").unwrap();
        let pids = processes(&program);
        assert!(seen(&pids), "no window: {pids:?}");
        let windows: Vec<isize> = wins::Lister::default().list(false).into_iter().filter(|(w, _)| pids.contains(&w.pid)).map(|(w, _)| w.hwnd).collect();
        put_away(&windows, vec![program.clone()]);
        // Whether it wants to end is its own business.
        std::thread::sleep(Duration::from_secs(1));
        println!("windows {}, still running {}", windows.len(), running(&program));
    }
}
