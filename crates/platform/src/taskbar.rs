//! Hiding the Windows taskbar, and always being able to bring it back.
//!
//! Before anything is hidden the original state is written to a file. As long as that file
//! exists the taskbar is ours to restore: on exit, by the guard process, or on the next start.
use crate::util::data_dir;
use smooth_core::config::Edge;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn note() -> PathBuf {
    data_dir().join("taskbar.txt")
}

/// Explorer's taskbars. The tray host of this app has the same class name and must not be touched.
pub fn explorer_bars() -> Vec<HWND> {
    let mut out = vec![];
    unsafe {
        for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut after = None;
            while let Ok(h) = FindWindowExW(None, after, class, None) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != GetCurrentProcessId() && crate::util::process_path(pid).is_some_and(|p| p.to_lowercase().ends_with("\\explorer.exe")) {
                    out.push(h);
                }
                after = Some(h);
            }
        }
    }
    out
}

/// Explorer's main taskbar, or 0. Another one than before means that Explorer has started anew.
pub fn main_bar() -> isize {
    explorer_bars().first().map_or(0, |h| crate::util::id(*h))
}

// Commands of Explorer's taskbar. Microsoft does not document the numbers. The official ways look for the first taskbar and may find
// ours, or end in a message that no program can open this.
const RUN: usize = 401;
const SHOW_DESKTOP: usize = 407;

fn command(bar: HWND, id: usize) -> bool {
    unsafe { PostMessageW(Some(bar), WM_COMMAND, WPARAM(id), LPARAM(0)).is_ok() }
}
/// Hide all windows, or bring back those that were hidden. Explorer keeps track of them.
pub fn toggle_desktop() -> bool {
    explorer_bars().first().is_some_and(|b| command(*b, SHOW_DESKTOP))
}
/// Close the Start menu of Windows. The same would open it, so only for when it is open.
pub fn close_start() {
    if let Some(b) = explorer_bars().first() {
        let _ = unsafe { PostMessageW(Some(*b), WM_SYSCOMMAND, WPARAM(SC_TASKLIST as usize), LPARAM(0)) };
    }
}
/// Open the Start menu of Windows. A hidden taskbar may be deaf to the command, so the keys come first. Never both: the second
/// would close it again.
pub fn open_start() {
    if !crate::keys::busy() && crate::keys::ctrl_esc() {
        return;
    }
    if let Some(b) = explorer_bars().first() {
        let mut explorer = 0;
        unsafe { GetWindowThreadProcessId(*b, Some(&mut explorer)) };
        let _ = unsafe { AllowSetForegroundWindow(explorer) };
        close_start();
    }
}
/// Open the window that runs a command, and bring it to the front. Waits for it, so not for the interface.
pub fn run_dialog() -> bool {
    let Some(bar) = explorer_bars().first().copied() else { return false };
    let mut explorer = 0;
    unsafe { GetWindowThreadProcessId(bar, Some(&mut explorer)) };
    let dialogs = || {
        let (mut out, mut after) = (vec![], None);
        while let Ok(h) = unsafe { FindWindowExW(None, after, w!("#32770"), None) } {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
            if pid == explorer && unsafe { IsWindowVisible(h) }.as_bool() {
                out.push(h);
            }
            after = Some(h);
        }
        out
    };
    let before = dialogs();
    if !command(bar, RUN) {
        return false;
    }
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(20));
        if let Some(h) = dialogs().into_iter().find(|h| !before.contains(h)) {
            crate::util::foreground(h);
            return true;
        }
    }
    false
}

fn data(h: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
}
fn state() -> u32 {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) as u32 }
}
fn set_state(state: u32) {
    if let Some(h) = explorer_bars().first() {
        let mut d = data(*h);
        d.lParam = LPARAM(state as isize);
        unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
    }
}

/// Whoever asks Explorer for something waits for its answer, and on some computers that takes very long. So a thread
/// of its own does the asking, one thing after the other, and the interface never stands still for it.
fn ask(what: impl FnOnce() + Send + 'static) {
    type Job = Box<dyn FnOnce() + Send>;
    static ASKER: OnceLock<Sender<Job>> = OnceLock::new();
    let asker = ASKER.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        crate::util::thread("taskbar", move || rx.into_iter().for_each(|job| job()));
        tx
    });
    let _ = asker.send(Box::new(what));
}
/// Wait until all that was asked so far is done, but not for longer than that.
pub fn finish(time: Duration) -> bool {
    let (tx, rx) = channel();
    ask(move || {
        let _ = tx.send(());
    });
    let since = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(()) => return true,
            Err(RecvTimeoutError::Timeout) if since.elapsed() < time => unsafe {
                // Explorer may be waiting for one of our windows itself. This lets them answer, and nothing else.
                let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
            },
            Err(_) => return false,
        }
    }
}

/// Kept on a taskbar that was made clear, so whoever puts it back knows, also another process. The value says what
/// it was like.
const CLEAR: PCWSTR = w!("Dawnbar.Clear");
const WAS_PLAIN: isize = 1;
const WAS_LAYERED: isize = 2;

/// Out of sight: a window that is entirely see-through also lets the mouse through. To Windows it stays a window that is shown, and it has to.
/// Programs that change the keyboard layout stop working without a taskbar, and Explorer has nothing to show again.
/// Waits for Explorer.
fn clear(h: HWND) {
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let layered = style & WS_EX_LAYERED.0 as isize != 0;
        if GetPropW(h, CLEAR).is_invalid() {
            let was = if layered { WAS_LAYERED } else { WAS_PLAIN };
            // Without the note nobody would make it solid again.
            if SetPropW(h, CLEAR, Some(HANDLE(was as _))).is_err() {
                return;
            }
        } else if layered && alpha(h) == Some(0) {
            return;
        }
        if !layered {
            SetWindowLongPtrW(h, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
        }
        if SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA).is_err() {
            solid(h);
        }
    }
}
fn is_clear(h: HWND) -> bool {
    alpha(h) == Some(0)
}
/// Every taskbar that can be seen goes: at once, and see-through as soon as Explorer has answered. One that cannot be made so stays hidden.
fn clear_all() {
    for h in explorer_bars() {
        cover_one(h);
        clear(h);
        if is_clear(h) && !unsafe { IsWindowVisible(h) }.as_bool() {
            let _ = unsafe { ShowWindowAsync(h, SW_SHOWNA) };
        }
    }
}
/// Not waiting: if Explorer hangs, the bar must not hang with it.
fn cover_one(h: HWND) -> bool {
    let seen = !is_clear(h) && unsafe { IsWindowVisible(h) }.as_bool();
    if seen {
        let _ = unsafe { ShowWindowAsync(h, SW_HIDE) };
    }
    seen
}
fn alpha(h: HWND) -> Option<u8> {
    let (mut a, mut how) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    unsafe { GetLayeredWindowAttributes(h, None, Some(&mut a), Some(&mut how)) }.ok()?;
    how.contains(LWA_ALPHA).then_some(a)
}
/// Undo `clear`. What can be seen comes first and needs no answer.
fn solid(h: HWND) {
    unsafe {
        let was = GetPropW(h, CLEAR).0 as isize;
        if was == 0 {
            return;
        }
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        if was == WAS_PLAIN {
            SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) & !(WS_EX_LAYERED.0 as isize));
        }
        let _ = RemovePropW(h, CLEAR);
    }
}

/// It is not ours, or is being given back, so nobody may hide it again. A copy that never took it leaves it alone, even
/// if there is a note of another one.
static RETURNED: AtomicBool = AtomicBool::new(true);

pub fn hidden() -> bool {
    note().exists()
}
pub fn hide() {
    ask(|| {
        let state = (!hidden()).then(state);
        if state.is_some_and(|s| smooth_core::store::write_atomic(&note(), s.to_string().as_bytes()).is_err()) {
            return;
        }
        RETURNED.store(false, SeqCst);
        // Out of sight first: that needs no answer.
        for h in explorer_bars() {
            cover_one(h);
        }
        clear_all();
        set_state(ABS_AUTOHIDE);
        clear_all();
    });
}
/// Hide what Explorer has made anew, such as the taskbar of another screen.
pub fn cover() {
    if RETURNED.load(SeqCst) || !hidden() {
        return;
    }
    if explorer_bars().into_iter().filter(|h| cover_one(*h)).count() > 0 {
        ask(|| {
            if !RETURNED.load(SeqCst) && hidden() {
                clear_all();
            }
        });
    }
}
/// After Explorer restarted: its new taskbar knows nothing of the old one.
pub fn cover_again() {
    cover();
    ask(|| {
        if !RETURNED.load(SeqCst) && hidden() {
            clear_all();
            // Being told makes Explorer arrange its taskbars anew, and it may show one of them again over that.
            if state() & ABS_AUTOHIDE == 0 {
                set_state(ABS_AUTOHIDE);
                clear_all();
            }
        }
    });
}
/// Put everything back, without waiting for Explorer longer than that. The guard does what is not done by then.
pub fn give_back(time: Duration) {
    ask(restore);
    if !time.is_zero() {
        finish(time);
        return;
    }
    // This copy goes on, so no guard looks after the rest.
    ask(|| {
        std::thread::sleep(Duration::from_millis(800));
        return_room();
    });
}
/// Put everything back. Safe to call at any time, from any process, but it waits for Explorer.
pub fn restore() {
    crate::tray::return_tasks();
    let Ok(t) = std::fs::read_to_string(note()) else { return };
    let bars = explorer_bars();
    if bars.is_empty() {
        // Explorer is not running; it will start with a visible taskbar and the note stays for later.
        return;
    }
    RETURNED.store(true, SeqCst);
    let show = || {
        for h in &bars {
            unsafe {
                let _ = ShowWindowAsync(*h, SW_SHOWNA);
            }
        }
    };
    show();
    bars.iter().for_each(|h| solid(*h));
    set_state(t.trim().parse().unwrap_or(ABS_ALWAYSONTOP));
    // Not before Explorer has answered. If it never does, there still is something for the guard to go by.
    let _ = std::fs::remove_file(note());
    // Another copy that is still running may have hidden it in the meantime.
    show();
}

/// A taskbar that hides itself can come back stuck in view, until the pointer passes over it.
/// Called once things have calmed down after `restore`.
pub fn settle() {
    let stuck = || unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        explorer_bars().into_iter().any(|h| {
            let mut r = RECT::default();
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let ok = IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool();
            let s = m.rcMonitor;
            let inside = (r.right.min(s.right) - r.left.max(s.left)).max(0) * (r.bottom.min(s.bottom) - r.top.max(s.top)).max(0);
            // In use, or meant to be there: not stuck.
            ok && inside * 2 > (r.right - r.left) * (r.bottom - r.top) && !PtInRect(&r, p).as_bool()
        })
    };
    let state = state();
    if state & ABS_AUTOHIDE != 0 && !hidden() && stuck() {
        set_state(ABS_ALWAYSONTOP);
        set_state(state);
    }
    return_room();
}

type Sides = (i32, i32, i32, i32);
fn sides(r: RECT) -> Sides {
    (r.left, r.top, r.right, r.bottom)
}
/// The edge of `screen` a taskbar lies along, also when it has moved out of view there, and how deep it is.
fn lies_along(screen: Sides, bar: Sides) -> Option<(Edge, i32)> {
    let (w, h) = (bar.2 - bar.0, bar.3 - bar.1);
    let (deep, upright) = (w.min(h), h > w);
    let (length, shared) = if upright {
        (screen.3 - screen.1, bar.3.min(screen.3) - bar.1.max(screen.1))
    } else {
        (screen.2 - screen.0, bar.2.min(screen.2) - bar.0.max(screen.0))
    };
    let near = |line: i32, from: i32, to: i32| (from - deep - 2..=to + deep + 2).contains(&line);
    let edge = match upright {
        true if near(screen.0, bar.0, bar.2) => Edge::Left,
        true if near(screen.2, bar.0, bar.2) => Edge::Right,
        false if near(screen.1, bar.1, bar.3) => Edge::Top,
        false if near(screen.3, bar.1, bar.3) => Edge::Bottom,
        _ => return None,
    };
    (deep > 0 && shared * 2 > length).then_some((edge, deep))
}
fn gap(screen: Sides, work: Sides, edge: Edge) -> i32 {
    match edge {
        Edge::Left => work.0 - screen.0,
        Edge::Top => work.1 - screen.1,
        Edge::Right => screen.2 - work.2,
        Edge::Bottom => screen.3 - work.3,
    }
}
fn with_gap(screen: Sides, mut work: Sides, edge: Edge, deep: i32) -> Sides {
    match edge {
        Edge::Left => work.0 = screen.0 + deep,
        Edge::Top => work.1 = screen.1 + deep,
        Edge::Right => work.2 = screen.2 - deep,
        Edge::Bottom => work.3 = screen.3 - deep,
    }
    work
}
/// The work area without what is still kept free for a taskbar that is out of sight. `own`: the edge of our bar and how deep our strip is.
/// Nothing if all is well, or if it is not the taskbar's: more than that is somebody else's.
fn without_bars(screen: Sides, work: Sides, bars: &[Sides], own: (Edge, i32)) -> Option<Sides> {
    let free = bars.iter().filter_map(|b| lies_along(screen, *b)).fold(work, |work, (edge, deep)| {
        let (kept, ours) = (gap(screen, work, edge), if edge == own.0 { own.1 } else { 0 });
        if kept > ours + 1 && kept <= deep + 2 && kept * 2 > deep { with_gap(screen, work, edge, ours) } else { work }
    });
    (free != work).then_some(free)
}
/// The other way round: the work area with room for a taskbar that is there to stay.
fn with_bars(screen: Sides, work: Sides, bars: &[Sides]) -> Option<Sides> {
    let room = bars.iter().filter_map(|b| lies_along(screen, *b)).fold(work, |work, (edge, deep)| if gap(screen, work, edge) < deep { with_gap(screen, work, edge, deep) } else { work });
    (room != work).then_some(room)
}
fn bar_sides() -> Vec<(HWND, Sides)> {
    let place = |h: HWND| {
        let mut r = RECT::default();
        unsafe { GetWindowRect(h, &mut r) }.ok().map(|_| (h, sides(r)))
    };
    explorer_bars().into_iter().filter_map(place).collect()
}
fn set_work_area(w: Sides, tell: bool) {
    let mut r = RECT { left: w.0, top: w.1, right: w.2, bottom: w.3 };
    let how = if tell { SPIF_SENDCHANGE } else { SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0) };
    let _ = unsafe { SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut r as *mut RECT as _), how) };
}
/// Where a maximised window goes when the work area changes: its frame lies a little outside of it, and stays so.
fn moved(window: Sides, was: Sides, now: Sides) -> Option<Sides> {
    const FRAME: i32 = 40;
    let edge = |w: i32, was: i32, now: i32| ((w - was).abs() <= FRAME).then_some(w + now - was);
    let to = (edge(window.0, was.0, now.0)?, edge(window.1, was.1, now.1)?, edge(window.2, was.2, now.2)?, edge(window.3, was.3, now.3)?);
    (to != window).then_some(to)
}
/// Explorer does that for everybody, but it does not know about this work area.
fn stretch_maximised(monitor: isize, was: Sides, now: Sides) {
    let mut after = None;
    while let Ok(h) = unsafe { FindWindowExW(None, after, None, None) } {
        after = Some(h);
        let mut r = RECT::default();
        unsafe {
            let here = IsZoomed(h).as_bool() && IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize == monitor;
            if !here || GetWindowRect(h, &mut r).is_err() {
                continue;
            }
            if let Some(to) = moved(sides(r), was, now) {
                let _ = SetWindowPos(h, None, to.0, to.1, to.2 - to.0, to.3 - to.1, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS);
            }
        }
    }
}
/// Windows 11 keeps the room of a hidden taskbar at the left or the right. What the work area of this screen should be then.
pub fn room_left_over(m: &crate::util::Monitor, edge: Edge, deep: i32) -> Option<Sides> {
    let (screen, work) = ((m.x, m.y, m.x + m.w, m.y + m.h), work_area(m.id)?);
    // Looking for the taskbars costs more, and there almost never is anything to find.
    let all = [Edge::Left, Edge::Top, Edge::Right, Edge::Bottom];
    if RETURNED.load(SeqCst) || !all.into_iter().any(|e| gap(screen, work, e) > if e == edge { deep + 1 } else { 1 }) {
        return None;
    }
    let bars: Vec<Sides> = bar_sides().into_iter().filter(|(h, _)| is_clear(*h) || !unsafe { IsWindowVisible(*h) }.as_bool()).map(|b| b.1).collect();
    without_bars(screen, work, &bars, (edge, deep))
}
/// Nobody is told: Explorer would work it out anew at once, and keep the room again.
pub fn take_room(monitor: isize, work: Sides) {
    ask(move || {
        if let (false, Some(was)) = (RETURNED.load(SeqCst), work_area(monitor)) {
            set_work_area(work, false);
            stretch_maximised(monitor, was, work);
        }
    });
}
/// After `restore`: Explorer may not know that its room was taken.
fn return_room() {
    if hidden() || state() & ABS_AUTOHIDE != 0 {
        return;
    }
    let bars: Vec<_> = bar_sides().into_iter().filter(|(h, _)| unsafe { IsWindowVisible(*h) }.as_bool()).collect();
    for (h, bar) in bars {
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if unsafe { GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m) }.as_bool() {
            if let Some(w) = with_bars(sides(m.rcMonitor), sides(m.rcWork), &[bar]) {
                set_work_area(w, true);
            }
        }
    }
}

/// The part of `m` along an edge, that many pixels deep.
pub fn strip_rect(m: &crate::util::Monitor, edge: Edge, deep: i32) -> RECT {
    let (d, all) = (deep.max(0), RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h });
    match edge {
        Edge::Bottom => RECT { top: all.bottom - d, ..all },
        Edge::Top => RECT { bottom: all.top + d, ..all },
        Edge::Left => RECT { right: all.left + d, ..all },
        Edge::Right => RECT { left: all.right - d, ..all },
    }
}

/// Whether `work` (`left, top, right, bottom`) still overlaps the reserved edge strip.
pub fn strip_uncovered(work: (i32, i32, i32, i32), m: &crate::util::Monitor, edge: Edge, deep: i32) -> bool {
    let s = strip_rect(m, edge, deep);
    deep > 0
        && match edge {
            Edge::Bottom => work.3 > s.top,
            Edge::Top => work.1 < s.bottom,
            Edge::Left => work.0 < s.right,
            Edge::Right => work.2 > s.left,
        }
}

/// Current work area of `monitor` as `(left, top, right, bottom)`.
pub fn work_area(monitor: isize) -> Option<(i32, i32, i32, i32)> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(HMONITOR(monitor as _), &mut info).as_bool() }.then(|| {
        let r = info.rcWork;
        (r.left, r.top, r.right, r.bottom)
    })
}

/// Reserves a strip along the screen edge, so maximised windows do not go under the bar.
pub struct Strip {
    hwnd: isize,
    /// How many requests Explorer has not answered yet, and when it last did.
    answers: Arc<Mutex<(u32, Instant)>>,
}
impl Strip {
    pub fn new(hwnd: isize, message: u32) -> Strip {
        ask(move || {
            let mut d = data(crate::util::hwnd(hwnd));
            d.uCallbackMessage = message;
            unsafe { SHAppBarMessage(ABM_NEW, &mut d) };
        });
        Strip { hwnd, answers: Arc::new(Mutex::new((0, Instant::now()))) }
    }
    /// How long ago Explorer did what it was asked. `None`: it is still at it, so the work area says nothing yet. On a busy
    /// computer that takes seconds.
    pub fn answered(&self) -> Option<Duration> {
        let a = self.answers.lock().unwrap();
        (a.0 == 0).then(|| a.1.elapsed())
    }
    pub fn set(&self, m: &crate::util::Monitor, edge: Edge, deep: i32) {
        let rc = strip_rect(m, edge, deep);
        let edge = match edge {
            Edge::Bottom => ABE_BOTTOM,
            Edge::Top => ABE_TOP,
            Edge::Left => ABE_LEFT,
            Edge::Right => ABE_RIGHT,
        };
        let (hwnd, answers) = (self.hwnd, self.answers.clone());
        answers.lock().unwrap().0 += 1;
        ask(move || {
            let mut d = data(crate::util::hwnd(hwnd));
            d.uEdge = edge;
            d.rc = rc;
            // No ABM_QUERYPOS: the bar's place is fixed, only the reservation matters.
            unsafe { SHAppBarMessage(ABM_SETPOS, &mut d) };
            let mut a = answers.lock().unwrap();
            *a = (a.0 - 1, Instant::now());
        });
    }
}
impl Drop for Strip {
    fn drop(&mut self) {
        let h = self.hwnd;
        ask(move || {
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(crate::util::hwnd(h))) };
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "shows the real desktop twice, run with Dawnbar replacing the taskbar"]
    fn show_desktop_minimizes_and_restores_a_window() {
        unsafe {
            let h = CreateWindowExW(WS_EX_APPWINDOW, w!("STATIC"), w!("Dawnbar test"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 80, 80, 240, 100, None, None, None, None).unwrap();
            let settle = || {
                let until = Instant::now() + Duration::from_millis(800);
                while Instant::now() < until {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            };
            settle();
            for minimized in [true, false] {
                assert!(toggle_desktop());
                settle();
                assert_eq!(IsIconic(h).as_bool(), minimized);
            }
            DestroyWindow(h).unwrap();
        }
    }

    #[test]
    fn a_window_made_clear_can_be_put_back() {
        unsafe {
            for ex in [WS_EX_TOOLWINDOW, WS_EX_TOOLWINDOW | WS_EX_LAYERED] {
                let h = CreateWindowExW(ex, w!("STATIC"), None, WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
                let before = GetWindowLongPtrW(h, GWL_EXSTYLE);
                // Twice changes nothing, and does not forget what it was like.
                for _ in 0..2 {
                    clear(h);
                    assert_eq!(alpha(h), Some(0));
                }
                solid(h);
                assert_eq!(GetWindowLongPtrW(h, GWL_EXSTYLE), before);
                assert!(alpha(h).is_none_or(|a| a == 255) && GetPropW(h, CLEAR).is_invalid());
                DestroyWindow(h).unwrap();
            }
        }
    }
    #[test]
    fn a_strip_lies_along_its_edge_and_is_known_when_it_is_lost() {
        let m = crate::util::Monitor { id: 1, name: String::new(), x: -1920, y: 120, w: 1920, h: 1200, scale: 1.0, primary: false };
        let all = (-1920, 120, 0, 1320);
        // The strip, the work area with just that taken off, and one where another bar took more.
        for (edge, strip, exact, more) in [
            (Edge::Bottom, (-1920, 1260, 0, 1320), (-1920, 120, 0, 1260), (-1920, 120, 0, 1200)),
            (Edge::Top, (-1920, 120, 0, 180), (-1920, 180, 0, 1320), (-1920, 220, 0, 1320)),
            (Edge::Left, (-1920, 120, -1860, 1320), (-1860, 120, 0, 1320), (-1800, 120, 0, 1320)),
            (Edge::Right, (-60, 120, 0, 1320), (-1920, 120, -60, 1320), (-1920, 120, -100, 1320)),
        ] {
            let r = strip_rect(&m, edge, 60);
            assert_eq!((r.left, r.top, r.right, r.bottom), strip, "{edge:?}");
            assert_eq!([all, exact, more].map(|w| strip_uncovered(w, &m, edge, 60)), [true, false, false], "{edge:?}");
            assert!(!strip_uncovered(all, &m, edge, 0), "nothing was asked for");
            // What somebody else takes at another edge does not count.
            let other = if edge.upright() { (all.0, 200, all.2, 1300) } else { (-1800, all.1, -100, all.3) };
            assert!(strip_uncovered(other, &m, edge, 60), "{edge:?}");
        }
    }
    #[test]
    fn the_room_of_a_hidden_taskbar_is_taken_and_given_back() {
        let s = (0, 0, 2560, 1440);
        let own = (Edge::Bottom, 80);
        // Ours at the bottom, and what Windows still keeps for its own one: work area, where that is, and what it should be.
        for (work, bar, right) in [
            ((0, 0, 2464, 1360), (2464, 0, 2560, 1440), (0, 0, 2560, 1360)),
            // Hidden by itself: only a line of it is on the screen.
            ((0, 0, 2464, 1360), (2558, 0, 2654, 1440), (0, 0, 2560, 1360)),
            ((96, 0, 2560, 1360), (0, 0, 96, 1440), (0, 0, 2560, 1360)),
            ((0, 96, 2560, 1360), (0, 0, 2560, 96), (0, 0, 2560, 1360)),
            ((0, 0, 2560, 1344), (0, 1344, 2560, 1440), (0, 0, 2560, 1360)),
        ] {
            assert_eq!(without_bars(s, work, &[bar], own), Some(right), "{bar:?}");
            assert_eq!(without_bars(s, right, &[bar], own), None, "once is enough");
        }
        let right = (2464, 0, 2560, 1440);
        assert_eq!(without_bars(s, (0, 0, 2260, 1360), &[right], own), None, "somebody else has a place there");
        assert_eq!(without_bars(s, (300, 0, 2560, 1360), &[right], own), None);
        assert_eq!(without_bars(s, (0, 0, 2464, 1360), &[(2560, 0, 5120, 48)], own), None, "a taskbar of another screen");
        assert_eq!(with_bars(s, s, &[right]), Some((0, 0, 2464, 1440)));
        assert_eq!(with_bars(s, (0, 0, 2464, 1440), &[right]), None);
        assert_eq!(with_bars((-1920, 0, 0, 1080), (-1920, 0, 0, 1080), &[(-1920, 1032, 0, 1080)]), Some((-1920, 0, 0, 1032)));
        // A maximised window, with its frame outside; a program that draws its own; and one that is not there.
        let (was, now) = ((0, 0, 2464, 1324), (0, 0, 2560, 1324));
        assert_eq!(moved((-16, -16, 2480, 1340), was, now), Some((-16, -16, 2576, 1340)));
        assert_eq!(moved((0, 0, 2464, 1324), was, now), Some(now));
        assert_eq!(moved((-16, -16, 2576, 1340), was, now), None, "it has gone there by itself");
        assert_eq!(moved((0, 0, 1200, 1324), was, now), None);
    }
    #[test]
    #[ignore = "opens a window of Windows for a moment"]
    fn the_run_window_comes_to_the_front() {
        assert!(run_dialog());
        std::thread::sleep(Duration::from_millis(200));
        unsafe {
            let h = GetForegroundWindow();
            let mut name = [0; 20];
            let n = GetClassNameW(h, &mut name) as usize;
            assert_eq!(String::from_utf16_lossy(&name[..n]), "#32770");
            PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        }
    }
    #[test]
    fn nobody_waits_for_an_explorer_that_does_not_answer() {
        let (tx, rx) = channel::<()>();
        let (done, order) = channel();
        let first = done.clone();
        ask(move || {
            let _ = rx.recv();
            let _ = first.send(1);
        });
        ask(move || {
            let _ = done.send(2);
        });
        assert!(!finish(Duration::from_millis(30)), "it is still busy, and we go on");
        drop(tx);
        assert!(finish(Duration::from_secs(5)));
        assert_eq!(order.iter().collect::<Vec<_>>(), [1, 2]);
    }
}
