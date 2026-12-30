//! Everything written outside the data folder: starting with Windows, the installed copy, and
//! the connection to Claude Code. All of it belongs to the current user and can be undone.
use crate::win::{call, Call};
use smooth_core::i18n::tr;
use smooth_core::store::write_atomic;
use smooth_core::APP;
use smooth_platform::{apps, taskbar, util};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::{w, Error, HSTRING};
use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS};
use windows::Win32::UI::WindowsAndMessaging::*;

type Done = windows::core::Result<()>;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager's switch for it.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const REMOVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Dawnbar";

const LICENCES: &str = "LICENCES.txt";

/// Where this program comes from, its licence, and those of what is built into it.
fn licence_text() -> String {
    [include_str!("../res/NOTICE.txt"), include_str!("../../../LICENSE"), include_str!("../res/THIRD-PARTY.txt")].join("\n\n")
}
/// The same as a file to be opened, also where nothing was installed.
pub fn licences() -> windows::core::Result<PathBuf> {
    let p = util::data_dir().join(LICENCES);
    std::fs::write(&p, licence_text()).map_err(wrong)?;
    Ok(p)
}

fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn wrong(m: impl std::fmt::Display) -> Error {
    Error::new(E_FAIL, m.to_string())
}

/// Whether what stands there still starts something.
fn starts(entry: &str) -> bool {
    let there = |p: &str| Path::new(p).is_file();
    there(&smooth_core::removal::split(entry, there).0)
}
/// The switch of Windows for a package, named in its manifest.
fn task() -> windows::core::Result<StartupTask> {
    StartupTask::GetAsync(&HSTRING::from("DawnbarStart"))?.join()
}
pub fn autostart() -> bool {
    if util::family().is_some() {
        return task().and_then(|t| t.State()).is_ok_and(|s| matches!(s, StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy));
    }
    let off = util::reg_bytes(HKEY_CURRENT_USER, APPROVED, APP).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0));
    !off && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some_and(|e| starts(&e))
}
/// The copy that was to start with Windows is gone or lies elsewhere now: then it is this one. Another copy that is
/// still there was chosen, and stays.
pub fn mend_autostart() {
    if util::family().is_none() && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some_and(|e| !starts(&e)) {
        let _ = util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{}\"", exe().display()));
    }
}
pub fn set_autostart(on: bool) -> Done {
    if util::family().is_some() {
        let t = task()?;
        if !on {
            return t.Disable();
        }
        return match t.RequestEnableAsync()?.join()? {
            StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy => Ok(()),
            // Switched off in Task Manager or in the settings. Then only the user can switch it on again, there.
            _ if util::open("ms-settings:startupapps") => Ok(()),
            _ => Err(E_FAIL.into()),
        };
    }
    util::reg_delete(HKEY_CURRENT_USER, APPROVED, APP);
    if on {
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{}\"", exe().display()))
    } else {
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
        Ok(())
    }
}

fn folder(var: &str, rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join(rest)
}
fn home() -> PathBuf {
    folder("LOCALAPPDATA", r"Programs\Dawnbar")
}
fn shortcut() -> PathBuf {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\Dawnbar.lnk")
}

/// The settings as an app of their own in the list. Its name goes with the language, which may have changed since.
fn settings_links() -> [(&'static str, PathBuf); 2] {
    [("vi", "C\u{e0}i \u{111}\u{1eb7}t Dawnbar.lnk"), ("", "Dawnbar Settings.lnk")].map(|(l, name)| (l, shortcut().with_file_name(name)))
}

/// Ask the running copy to leave, and wait until its file is free.
fn stop(file: &Path) -> Done {
    call(Call::Quit);
    for _ in 0..60 {
        if !file.exists() || std::fs::OpenOptions::new().write(true).open(file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(wrong(tr("Dawnbar is still running")))
}

/// Whether this is the installed copy, and not one that runs from where it was downloaded to.
pub fn installed() -> bool {
    util::family().is_some() || exe() == home().join("dawnbar.exe")
}
/// Install from inside the running program. A second process does it, as this one has to leave for the installed copy.
pub fn begin() -> Done {
    Command::new(exe()).arg("--install").spawn().map(drop).map_err(wrong)
}
/// Whether this file is the setup program: the same program under another name, so that one file is all there is to pass on.
pub fn is_setup() -> bool {
    exe().file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup"))
}
/// The Vietnamese text on a Vietnamese Windows, English everywhere else.
fn say(vi: &'static str, en: &'static str) -> &'static str {
    if smooth_core::i18n::language_code() == "vi" { vi } else { en }
}
/// What is chosen while installing. Installing again changes from one to the other.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Light,
    Full,
    /// As the file beside the setup program says.
    Given,
}
impl Kind {
    pub fn told(args: &[String]) -> Option<Kind> {
        let has = |f: &str| args.iter().any(|a| a == f);
        if has("--given") { Some(Kind::Given) } else if has("--full") { Some(Kind::Full) } else { has("--light").then_some(Kind::Light) }
    }
}
/// The settings somebody has put beside the setup program, under the same name.
fn given() -> Option<smooth_core::config::Config> {
    smooth_core::config::Config::given(&std::fs::read_to_string(exe().with_extension("toml")).ok()?)
}
/// Write what other computers can have of the settings here.
pub fn share(file: &str) -> Done {
    if file.is_empty() {
        return Err(wrong("--share FILE"));
    }
    smooth_core::config::Config::load(&crate::app::file("config.toml")).for_others().save(Path::new(file)).map_err(wrong)
}
/// `None`: rather not install.
fn ask_kind(prepared: bool) -> Option<Kind> {
    use windows::core::{s, HRESULT, PCWSTR};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::UI::Controls::*;
    type Ask = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut windows::core::BOOL) -> HRESULT;
    const LIGHT: i32 = 101;
    const FULL: i32 = 102;
    const GIVEN: i32 = 103;
    let head = HSTRING::from(say("Cài Dawnbar cho tài khoản này", "Install Dawnbar for this account"));
    let text = HSTRING::from(say(
        "Dawnbar có thể thay thanh taskbar, menu Start và Alt+Tab. Bạn chọn từng thứ ở lần mở đầu, chưa chọn thì chưa thay gì. Không cần quyền quản trị, không sửa tệp hệ thống. Gỡ trong Settings > Apps là giao diện Windows cũ trở lại.",
        "It can take the place of the taskbar, Start and Alt+Tab. You choose each of them when it starts for the first time; until then nothing is replaced. It needs no administrator rights and changes no system files. Remove it under Settings > Apps, and the Windows taskbar is back.",
    ));
    let light = HSTRING::from(say(
        "Nhẹ\nÍt hiệu ứng, ẩn ô Disk/RAM/CPU trên thanh. Mọi chức năng vẫn còn, bật lại được trong Settings.",
        "Light\nFewer effects, no disk, memory and processor islands. Everything is still there and can be switched on in the settings.",
    ));
    let full = HSTRING::from(say("Đầy đủ\nĐủ hiệu ứng và các ô trên thanh.", "Full\nAll effects and islands."));
    let ready = HSTRING::from(say("Theo cấu hình kèm sẵn\nMàu, kích thước và các ô như người gửi bộ cài đã chỉnh.", "As prepared\nColours, sizes and islands the way whoever sent this has set them."));
    let buttons = [TASKDIALOG_BUTTON { nButtonID: GIVEN, pszButtonText: PCWSTR(ready.as_ptr()) }, TASKDIALOG_BUTTON { nButtonID: LIGHT, pszButtonText: PCWSTR(light.as_ptr()) }, TASKDIALOG_BUTTON { nButtonID: FULL, pszButtonText: PCWSTR(full.as_ptr()) }];
    // The first one only when there is something for it.
    let buttons = &buttons[if prepared { 0 } else { 1 }..];
    let how = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        dwFlags: TDF_USE_COMMAND_LINKS | TDF_ALLOW_DIALOG_CANCELLATION,
        dwCommonButtons: TDCBF_CANCEL_BUTTON,
        pszWindowTitle: w!("Dawnbar Setup"),
        pszMainInstruction: PCWSTR(head.as_ptr()),
        pszContent: PCWSTR(text.as_ptr()),
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        nDefaultButton: if prepared { GIVEN } else { LIGHT },
        ..Default::default()
    };
    let mut chosen = 0;
    // Looked up while running: only version 6 has it, which a program without our manifest does not get.
    let shown = unsafe {
        LoadLibraryW(w!("comctl32.dll")).ok().and_then(|m| GetProcAddress(m, s!("TaskDialogIndirect"))).is_some_and(|f| {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, Ask>(f)(&how, &mut chosen, std::ptr::null_mut(), std::ptr::null_mut()).is_ok()
        })
    };
    if !shown {
        let text = HSTRING::from(say("Cài Dawnbar ở chế độ Nhẹ?\n\nYes: Nhẹ\nNo: Đầy đủ", "Install Dawnbar with light settings?\n\nYes: light\nNo: full"));
        chosen = match unsafe { MessageBoxW(None, &text, w!("Dawnbar Setup"), MB_YESNOCANCEL | MB_ICONQUESTION | MB_SETFOREGROUND) } {
            IDYES => LIGHT,
            IDNO => FULL,
            _ => 0,
        };
    }
    match chosen {
        LIGHT => Some(Kind::Light),
        FULL => Some(Kind::Full),
        GIVEN => Some(Kind::Given),
        _ => None,
    }
}
/// Install. Whether it starts with Windows is asked by the program itself. `--silent` asks nothing and starts nothing, for many computers in a row; `--light` or `--full`
/// says which it is to be. `--replace`: in the place of the taskbar, Start and Alt+Tab from the start.
pub fn setup(args: &[String]) -> Done {
    // Before that, Windows cannot show what Dawnbar is drawn with.
    if util::build() < 19041 {
        return Err(wrong(say("Dawnbar cần Windows 10 phiên bản 2004 trở lên, hoặc Windows 11.", "Dawnbar needs Windows 10 version 2004 or later, or Windows 11.")));
    }
    let mut kind = Kind::told(args);
    let given = given();
    if kind == Some(Kind::Given) && given.is_none() {
        return Err(wrong(say("Không đọc được file cấu hình cạnh bộ cài.", "The settings file beside the setup program cannot be read.")));
    }
    if !args.iter().any(|a| a == "--silent") && kind.is_none() {
        kind = ask_kind(given.is_some());
        if kind.is_none() {
            return Ok(());
        }
    }
    let to = home().join("dawnbar.exe");
    // A copy that is running writes its settings when it ends.
    stop(&to)?;
    let file = crate::app::file("config.toml");
    let mut config = first_config(&file, kind, given.as_ref());
    if args.iter().any(|a| a == "--replace") {
        // Only what was named: the other questions of the first run count as answered with no.
        if !config.general.welcomed {
            config.ask_first();
        }
        config.replace_shell(true);
        config.general.welcomed = true;
    }
    std::fs::create_dir_all(util::data_dir()).and_then(|_| config.save(&file)).map_err(wrong)?;
    install(!args.iter().any(|a| a == "--silent"))
}
/// Settings that are there already are kept, apart from what was chosen. Looking for updates is switched off, as those would
/// put the original in place of this version. Nothing chosen: a new computer gets what was prepared, or else light.
fn first_config(file: &Path, kind: Option<Kind>, given: Option<&smooth_core::config::Config>) -> smooth_core::config::Config {
    let kind = kind.or((!file.exists()).then_some(if given.is_some() { Kind::Given } else { Kind::Light }));
    let mut c = smooth_core::config::Config::load(file);
    match kind {
        Some(Kind::Light) => c.lighten(),
        Some(Kind::Full) => c.fill(),
        Some(Kind::Given) => c = given.map_or(c.clone(), |g| c.dressed_like(g)),
        None => {}
    }
    c.general.updates = false;
    c
}
/// Copy this program to the user's programs, with a shortcut and an entry in Installed apps.
/// `start`: and go on with that copy.
pub fn install(start: bool) -> Done {
    // Shortcuts are written by a COM object.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let (from, to) = (exe(), home().join("dawnbar.exe"));
    if from != to {
        stop(&to)?;
        std::fs::create_dir_all(home()).map_err(wrong)?;
        std::fs::copy(&from, &to).map_err(wrong)?;
    }
    std::fs::write(home().join(LICENCES), licence_text()).map_err(wrong)?;
    let path = to.to_string_lossy();
    apps::write_link(&shortcut(), &path, "", tr("A shell for Windows 11"))?;
    let links = settings_links();
    let ours = links.iter().position(|l| l.0 == smooth_core::i18n::language_code()).unwrap_or(1);
    let _ = std::fs::remove_file(&links[1 - ours].1);
    apps::write_link(&links[ours].1, &path, "--settings", say("\u{110}\u{1ed5}i m\u{e0}u, k\u{ed}ch th\u{1b0}\u{1edb}c v\u{e0} c\u{e1}c ph\u{1ea7}n c\u{1ee7}a Dawnbar", "Colours, sizes and parts of Dawnbar"))?;
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    for (k, v) in [
        ("DisplayName", APP),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", env!("CARGO_PKG_AUTHORS")),
        ("DisplayIcon", &path),
        ("InstallLocation", &home().to_string_lossy()),
        // The button Modify in the settings of Windows, under Apps.
        ("ModifyPath", &format!("\"{path}\" --settings")),
        ("UninstallString", &format!("\"{path}\" --uninstall")),
        ("QuietUninstallString", &format!("\"{path}\" --uninstall --silent")),
    ] {
        util::reg_set_text(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    for (k, v) in [("EstimatedSize", size), ("NoModify", 0), ("NoRepair", 1)] {
        util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    if from != to {
        // From now on Windows starts the installed copy, not the downloaded one.
        if util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some() {
            util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{path}\""))?;
        }
        if !start {
            return Ok(());
        }
        let spawn = |flags: u32| Command::new(&to).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(flags).spawn();
        let base = CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0;
        spawn(base | CREATE_BREAKAWAY_FROM_JOB.0).or_else(|_| spawn(base)).map_err(wrong)?;
    }
    Ok(())
}

/// After an update: *Installed apps* in Windows should show the version that is there now.
pub fn refresh() {
    let to = home().join("dawnbar.exe");
    if exe() != to || util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").is_none() {
        return;
    }
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    let _ = util::reg_set_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, "EstimatedSize", size);
}

/// Undo all of it. Settings and lists are deleted only when the user says so. `silent`: nothing is asked, and they stay.
pub fn uninstall(silent: bool) -> Done {
    let ask = |text: &str, kind| unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), kind | MB_SETFOREGROUND) };
    if !silent && ask(tr("Remove Dawnbar from this computer?"), MB_YESNO | MB_ICONQUESTION) != IDYES {
        return Ok(());
    }
    let to = home().join("dawnbar.exe");
    call(Call::Quit);
    std::thread::sleep(Duration::from_millis(1500));
    taskbar::restore();
    if claude_undo().is_ok() {
        // Both were only there to give the status line back.
        for f in [earlier_line(), before_us(&claude_settings())] {
            let _ = std::fs::remove_file(f);
        }
    }
    set_autostart(false)?;
    let _ = std::fs::remove_file(shortcut());
    for (_, l) in settings_links() {
        let _ = std::fs::remove_file(l);
    }
    crate::update::clean_beside(&to);
    util::reg_delete_tree(HKEY_CURRENT_USER, REMOVE);
    // A folder chosen by a variable may hold more than our files.
    let ours = std::env::var_os("DAWNBAR_HOME").is_none() && util::data_dir().exists();
    if ours && !silent && ask(tr("Delete your settings, notes and lists too?"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
        let _ = std::fs::remove_dir_all(util::data_dir());
    } else if ours {
        smooth_core::store::forget(&util::data_dir());
    }
    if !silent {
        ask(tr("Dawnbar has been removed."), MB_OK | MB_ICONINFORMATION);
    }
    let _ = std::fs::remove_file(home().join(LICENCES));
    if exe() == to {
        // A running program cannot delete itself, so a command does it a moment later:
        // this one file, and its folder if nothing else is in it.
        let line = format!("/C ping -n 4 127.0.0.1 >nul & del /q \"{}\" & rmdir \"{}\"", to.display(), home().display());
        Command::new(util::system("cmd.exe")).raw_arg(line).current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(wrong)?;
    } else {
        let _ = std::fs::remove_file(&to);
        let _ = std::fs::remove_dir(home());
    }
    Ok(())
}

pub fn failed(e: &Error) {
    if std::env::var_os("DAWNBAR_TEST").is_some() {
        return eprintln!("{e}");
    }
    unsafe {
        MessageBoxW(None, &HSTRING::from(e.message()), w!("Dawnbar"), MB_OK | MB_ICONERROR);
    }
}

// Claude Code tells its status line command how much of the limits is used. Being that command
// is the documented way to know, and needs no access to the user's account.

const FLAG: &str = "--claude-statusline";

fn claude_settings() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| folder("USERPROFILE", ".claude")).join("settings.json")
}
/// Whose limits a status line tells. Who has several accounts gives each a folder of its own; the usual one is where every program is sent.
fn claude_account() -> String {
    let usual = util::reg_text(HKEY_CURRENT_USER, "Environment", "CLAUDE_CONFIG_DIR").map_or_else(|| folder("USERPROFILE", ".claude"), PathBuf::from);
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).filter(|d| *d != usual);
    dir.map_or(String::new(), |d| smooth_core::usage::claude_account(&d.to_string_lossy()))
}
/// How the settings of Claude Code were before Dawnbar first changed them.
fn before_us(settings: &Path) -> PathBuf {
    settings.with_extension("json.before-dawnbar")
}
/// The status line the user had before, which keeps working.
fn earlier_line() -> PathBuf {
    util::data_dir().join("claude-line.txt")
}
fn read_settings() -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let p = claude_settings();
    match std::fs::read_to_string(&p) {
        Ok(t) if t.trim().is_empty() => Ok(Default::default()),
        Ok(t) => match serde_json::from_str(t.trim_start_matches('\u{feff}')) {
            Ok(serde_json::Value::Object(m)) => Ok(m),
            // Better not to touch a file we do not understand.
            _ => Err(format!("{}: {}", tr("This file cannot be read"), p.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn write_settings(m: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(m)).map_err(|e| e.to_string())?;
    write_atomic(&claude_settings(), (text + "\n").as_bytes()).map_err(|e| e.to_string())
}
fn line_of(m: &serde_json::Map<String, serde_json::Value>) -> Option<&str> {
    m.get("statusLine")?.get("command")?.as_str()
}
/// Connected, and to a copy of Dawnbar that is still there: whoever moves or deletes it can connect again.
pub fn claude_ready() -> bool {
    read_settings().is_ok_and(|m| line_of(&m).is_some_and(|l| l.contains(FLAG) && copy(l).is_none_or(|p| p.symlink_metadata().is_ok())))
}
/// Which copy of Dawnbar a status line runs. `None` if that is not plain to see: whoever has put a command of their own around it knows better.
fn copy(line: &str) -> Option<&Path> {
    let before = line.split_once(FLAG)?.0.trim();
    let p = before.strip_prefix('"').and_then(|p| p.strip_suffix('"')).unwrap_or(before);
    (Path::new(p).is_absolute() && !p.contains('"') && p.matches(':').count() == 1).then_some(Path::new(p))
}
/// Called only when the user asks for it.
pub fn claude_setup() -> Result<(), String> {
    let mut m = read_settings()?;
    let p = claude_settings();
    if !p.parent().is_some_and(|d| d.is_dir()) {
        return Err(tr("Claude Code was not found on this computer").into());
    }
    match line_of(&m) {
        Some(c) if c.contains(FLAG) => {}
        Some(c) => write_atomic(&earlier_line(), c.as_bytes()).map_err(|e| e.to_string())?,
        None => {
            let _ = std::fs::remove_file(earlier_line());
        }
    }
    let copy = before_us(&p);
    if p.exists() && !copy.exists() {
        std::fs::copy(&p, &copy).map_err(|e| e.to_string())?;
    }
    // Runs in whatever shell Claude Code uses: forward slashes work in all of them.
    // The folder of a package changes with each version; the name Windows keeps for it does not.
    let own = if util::family().is_some() { folder("LOCALAPPDATA", r"Microsoft\WindowsApps\dawnbar.exe") } else { exe() };
    let path = util::short_path(&own).replace('\\', "/");
    let path = if path.contains(' ') { format!("\"{path}\"") } else { path };
    let mut line = m.get("statusLine").and_then(|l| l.as_object()).cloned().unwrap_or_default();
    line.insert("type".into(), "command".into());
    line.insert("command".into(), format!("{path} {FLAG}").into());
    m.insert("statusLine".into(), line.into());
    write_settings(m)
}
/// Give the user their own status line back, and forget what Claude Code told.
pub fn claude_undo() -> Result<(), String> {
    for (_, f) in smooth_core::store::claude_files(&util::data_dir()) {
        let _ = std::fs::remove_file(f);
    }
    let mut m = read_settings()?;
    if !line_of(&m).is_some_and(|c| c.contains(FLAG)) {
        return Ok(());
    }
    match std::fs::read_to_string(earlier_line()) {
        Ok(c) => m["statusLine"]["command"] = c.into(),
        Err(_) => {
            m.shift_remove("statusLine");
        }
    }
    write_settings(m)
}

/// Windows would look in its own folder first and find the `bash` of its Linux subsystem there.
fn git_bash() -> Option<PathBuf> {
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase();
    let path = std::env::var_os("PATH")?;
    let told = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from);
    let found = std::env::split_paths(&path).filter(|d| {
        let d = d.to_string_lossy().to_lowercase();
        !d.starts_with(&windows) && !d.contains("windowsapps")
    });
    told.into_iter().chain(found.map(|d| d.join("bash.exe"))).find(|p| p.is_file())
}

/// The status line itself: remember the limits, then print what the user's own line prints.
pub fn claude_line() {
    let mut json = String::new();
    let _ = std::io::stdin().read_to_string(&mut json);
    let plan = smooth_core::usage::claude(&json, util::now());
    let file = crate::jobs::claude_file(&claude_account());
    if let Some(note) = smooth_core::usage::claude_note(&std::fs::read_to_string(&file).unwrap_or_default(), &json) {
        let _ = write_atomic(&file, note.as_bytes());
    }
    if let Ok(line) = std::fs::read_to_string(earlier_line()) {
        let bash = (std::env::var_os("MSYSTEM").is_some() || std::env::var_os("SHELL").is_some()).then(git_bash).flatten();
        let args = if bash.is_some() { &["-c"][..] } else { &["-NoProfile", "-Command"][..] };
        let mut c = Command::new(bash.unwrap_or_else(|| util::system(r"WindowsPowerShell\v1.0\powershell.exe").into()));
        c.args(args).arg(line).stdin(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
        if let Ok(mut p) = c.spawn() {
            if let Some(mut i) = p.stdin.take() {
                let _ = i.write_all(json.as_bytes());
            }
            let _ = p.wait();
            return;
        }
    }
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let ai = smooth_core::config::Config::load(&crate::app::file("config.toml")).ai;
    let what = if ai.count == smooth_core::config::Count::Left { "left" } else { "used" };
    let mut out = v.pointer("/model/display_name").and_then(|m| m.as_str()).unwrap_or("Claude").to_string();
    for w in plan.iter().flat_map(|p| &p.windows) {
        out += &format!(" · {} {:.0}% {what}", if w.length < 86400 { "5h" } else { "7d" }, ai.shown(w.used / 100.0) * 100.0);
    }
    println!("{out}");
}

#[cfg(test)]
mod tests {
    use super::{copy, first_config, starts, Kind};
    use smooth_core::config::{Config, Saving};
    use std::path::Path;

    #[test]
    fn setup_keeps_the_settings_that_are_there() {
        let f = std::env::temp_dir().join(format!("smooth-setup-{}.toml", std::process::id()));
        let new = first_config(&f, None, None);
        let mut sent = Config::default();
        (sent.look.tint, sent.general.name) = (0.7, "Lan".into());
        let as_sent = first_config(&f, None, Some(&sent));
        assert_eq!((as_sent.look.tint, as_sent.look.saving, as_sent.general.name.as_str()), (0.7, Saving::Windows, ""));
        assert!(new.look.saving == Saving::Always && !new.general.updates, "a new computer");
        assert_eq!(first_config(&f, Some(Kind::Full), None).bar, Config::default().bar);
        std::fs::write(&f, "[general]\nname = \"Nam\"\nupdates = true\n[look]\ntint = 0.5\n").unwrap();
        let (kept, light) = (first_config(&f, None, Some(&sent)), first_config(&f, Some(Kind::Light), None));
        let dressed = first_config(&f, Some(Kind::Given), Some(&sent));
        assert_eq!((dressed.look.tint, dressed.general.name.as_str()), (0.7, "Nam"), "only when it is asked for");
        let _ = std::fs::remove_file(&f);
        assert_eq!((kept.general.name.as_str(), kept.general.updates, kept.look.tint), ("Nam", false, 0.5));
        assert_eq!(kept.bar, Config::default().bar);
        assert_eq!((light.general.name.as_str(), light.look.saving, light.look.tint), ("Nam", Saving::Always, 0.5));
    }

    #[test]
    fn notices_that_the_copy_to_start_is_gone() {
        let here = std::env::current_exe().unwrap().display().to_string();
        assert!(starts(&format!("\"{here}\"")) && starts(&here) && starts(&format!("\"{here}\" --later")));
        for gone in [format!("\"{here}.gone.exe\""), String::new(), r#""C:\Nowhere\dawnbar.exe"#.into()] {
            assert!(!starts(&gone), "{gone}");
        }
    }
    #[test]
    fn knows_which_copy_a_status_line_runs() {
        assert_eq!(copy("C:/Apps/dawnbar.exe --claude-statusline"), Some(Path::new("C:/Apps/dawnbar.exe")));
        assert_eq!(copy("\"C:/My Apps/dawnbar.exe\" --claude-statusline"), Some(Path::new("C:/My Apps/dawnbar.exe")));
        for own in [
            "bash -c 'C:/Apps/dawnbar.exe --claude-statusline | head -1'",
            "& \"C:/Apps/dawnbar.exe\" --claude-statusline",
            "C:/wrap.exe C:/Apps/dawnbar.exe --claude-statusline",
            "~/dawnbar.exe --claude-statusline",
            "ccusage statusline",
        ] {
            assert_eq!(copy(own), None, "{own}");
        }
    }
}
