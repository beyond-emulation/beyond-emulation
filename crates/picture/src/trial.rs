use crate::change::{placed, SHARP, SMOOTH, TIMES};
use crate::live::{Shown, View};
use crate::twin::{keep, settle};
use game::{Args, Game, With};
use session::{Picture, Script};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::StationsAndDesktops::{GetThreadDesktop, GetUserObjectInformationW, UOI_NAME};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const HOW: &str = "port picture GAME live --from MOMENT [--keys FILE | --press LINES] [--seconds N] [--size WxH] [--smooth] [--plain] [--jitter MS] [--show FOLDER] [--every MS]    on a hidden desktop only";
const FRAME: Duration = Duration::from_millis(10);
const ASKED: Duration = Duration::from_millis(15);
const START: Duration = Duration::from_millis(1500);

fn hidden() -> bool {
    let mut name = [0u16; 128];
    let mut bytes = 0;
    let told = unsafe { GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()) as _, UOI_NAME, name.as_mut_ptr().cast(), size_of_val(&name) as u32, &mut bytes) };
    told != 0 && String::from_utf16_lossy(&name).starts_with("hidden_")
}

struct Parent(HWND);

impl Parent {
    fn open(width: i32, height: i32) -> Result<Parent, String> {
        let class: Vec<u16> = "PortKitPictureTrial".encode_utf16().chain([0]).collect();
        unsafe {
            SetProcessDPIAware();
            let instance = GetModuleHandleW(null());
            RegisterClassW(&WNDCLASSW { hInstance: instance, lpfnWndProc: Some(DefWindowProcW), lpszClassName: class.as_ptr(), ..Default::default() });
            let mut whole = RECT { left: 0, top: 0, right: width, bottom: height };
            AdjustWindowRect(&mut whole, WS_POPUP, 0);
            let window = CreateWindowExW(0, class.as_ptr(), null(), WS_POPUP, 0, 0, whole.right - whole.left, whole.bottom - whole.top, null_mut(), null_mut(), instance, null());
            if window.is_null() {
                return Err("no window for the check".into());
            }
            ShowWindow(window, SW_SHOWNA);
            Ok(Parent(window))
        }
    }

    fn pump(&self) {
        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
        }
    }
}

impl Drop for Parent {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

fn unlike(a: &Picture, b: &Picture) -> (f64, usize) {
    let mut all = 0u64;
    let mut strong = 0;
    for (a, b) in a.pixels.iter().zip(&b.pixels) {
        let most = [16, 8, 0].map(|shift| (a >> shift & 255).abs_diff(b >> shift & 255)).into_iter().max().unwrap_or(0);
        all += most as u64;
        strong += (most > 64) as usize;
    }
    (all as f64 / a.pixels.len().max(1) as f64, strong)
}

fn part(mut all: Vec<f64>, share: f64) -> f64 {
    all.sort_by(f64::total_cmp);
    all.get(((all.len().max(1) - 1) as f64 * share) as usize).copied().unwrap_or(0.0)
}

fn even(log: &[Shown]) -> String {
    let pairs: Vec<(f64, f64)> = log.windows(2).filter(|two| two[0].late == 0.0 && two[1].late == 0.0).map(|two| (two[1].at - two[0].at, two[1].game - two[0].game)).collect();
    let apart = |share: f64| part(pairs.iter().map(|(real, game)| (real - game).abs()).collect(), share);
    let gap = |share: f64| part(pairs.iter().map(|two| two.0).collect(), share);
    let cost = |share: f64| part(log.iter().map(|one| one.cost).collect(), share);
    format!(
        "{} showings; from one to the next {:.2} ms (half), {:.2} (99 of 100), {:.2} (longest); cost {:.1}, {:.1}, {:.1} ms; the world went on by as much as the clock within {:.2} ms (half), {:.2} (99 of 100), {:.2} (all)",
        log.len(), gap(0.5), gap(0.99), gap(1.0), cost(0.5), cost(0.99), cost(1.0), apart(0.5), apart(0.99), apart(1.0)
    )
}

struct Told {
    late: u64,
    slow: u64,
    longest: f64,
    told: Vec<String>,
}

pub fn live(all: &[String]) -> Result<(), String> {
    let args = Args::read(all, &["from", "keys", "press", "seconds", "size", "jitter", "show", "every"], &["smooth", "plain", "bare"])?;
    if !hidden() {
        return Err("this check opens a window: run it on a hidden desktop".into());
    }
    let name = args.need(0, HOW)?.to_string();
    let text = match (args.after("keys"), args.after("press")) {
        (Some(path), _) => String::from_utf8(game::read(path.as_ref())?).map_err(|e| e.to_string())?,
        (_, Some(lines)) => lines.replace(';', "\n"),
        _ => String::new(),
    };
    let size = args.after("size").unwrap_or("1280x960").split_once('x').and_then(|(w, h)| Some((w.parse::<i32>().ok()?, h.parse::<i32>().ok()?))).ok_or(HOW)?;
    let (seconds, jitter, every) = (args.number("seconds")?.unwrap_or(10), args.number("jitter")?.unwrap_or(0), args.number("every")?.unwrap_or(1000).max(100));
    let (smooth, plain, bare) = (args.has("smooth"), args.has("plain"), args.has("bare"));
    let show = args.after("show").map(PathBuf::from);
    if let Some(folder) = &show {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    let from = args.after("from").ok_or(HOW)?.to_string();
    let parent = Parent::open(size.0, size.1)?;
    let (tell, told) = channel::<Arc<View>>();
    let (stop, held, holds) = (AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false));
    std::thread::scope(|scope| {
        let work = scope.spawn(|| -> Result<(Told, Picture), String> {
            let game = Game::open(&name)?;
            let mut session = game.load_with(&game.moment(&from)?, &With { bare, ..With::default() })?;
            let view = placed(&mut session, &game)?;
            session.switch(SHARP, !plain)?;
            session.switch(SMOOTH, smooth || plain)?;
            tell.send(view.clone()).map_err(|e| e.to_string())?;
            let mut script = Script::new(&text)?;
            let begun = Instant::now();
            let (mut frames, mut seen) = (0u32, Told { late: 0, slow: 0, longest: 0.0, told: Vec::new() });
            while !stop.load(Ordering::Acquire) {
                if holds.load(Ordering::Acquire) {
                    settle(&view.stage)?;
                    held.store(true, Ordering::Release);
                    std::thread::sleep(FRAME);
                    continue;
                }
                let shift = if jitter > 0 { Duration::from_millis((frames as u64 * 7919) % (jitter + 1)) } else { Duration::ZERO };
                let due = begun + FRAME * frames + shift;
                let now = Instant::now();
                if now < due {
                    std::thread::sleep(due - now);
                } else {
                    seen.late += (now - due > FRAME) as u64;
                }
                let frame = Instant::now();
                view.stage.ask();
                session.play(&mut script, None, Some(10))?;
                let took = frame.elapsed().as_secs_f64() * 1000.0;
                seen.slow += (took > 10.0) as u64;
                seen.longest = seen.longest.max(took);
                frames += 1;
            }
            let mut picture = Picture::default();
            session.picture((TIMES, TIMES), &mut picture);
            seen.told = session.told().into_iter().filter(|told| told.starts_with(SHARP) || told.starts_with(SMOOTH) || told.starts_with("Steady")).collect();
            Ok((seen, picture))
        });
        let view = match told.recv() {
            Ok(view) => view,
            Err(_) => return work.join().map_err(|_| "the game's thread fell")?.map(drop),
        };
        let place = [0, 0, size.0, size.1];
        let begun = Instant::now();
        let (mut covered, mut asked, mut next) = (None, 0u32, START);
        let mut took = Vec::new();
        while begun.elapsed() < Duration::from_secs(seconds) && !work.is_finished() {
            parent.pump();
            let ask = Instant::now();
            if view.show(parent.0 as isize, place, None) && covered.is_none() {
                covered = Some(begun.elapsed());
            }
            took.push(ask.elapsed().as_secs_f64() * 1000.0);
            if let Some(folder) = show.as_deref().filter(|_| begun.elapsed() > next) {
                if let Some(picture) = view.picture() {
                    keep(&Path::new(folder).join(format!("live-{from}-{asked:02}.png")), &picture)?;
                }
                asked += 1;
                next = begun.elapsed() + Duration::from_millis(every);
            }
            std::thread::sleep(ASKED);
        }
        let log = view.log();
        holds.store(true, Ordering::Release);
        let wait = Instant::now();
        while !held.load(Ordering::Acquire) && !work.is_finished() && wait.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(FRAME);
        }
        let fours = [0, 0, (view.stage.plan.dots.0 * TIMES) as i32, (view.stage.plan.dots.1 * TIMES) as i32];
        view.show(parent.0 as isize, fours, None);
        std::thread::sleep(Duration::from_millis(200));
        let ours = view.picture();
        stop.store(true, Ordering::Release);
        let (seen, theirs) = work.join().map_err(|_| "the game's thread fell")??;
        view.hide();
        view.close();
        println!("covered the window after {} ms; asking took at most {:.2} ms", covered.map_or("never".into(), |after: Duration| after.as_millis().to_string()), part(took, 1.0));
        println!("{}", even(&log[log.len().min(30)..]));
        if let Some(folder) = &show {
            let lines: String = log.iter().map(|one| format!("{:.3} {:.3} {} {:.3} {:.2} {:.2} {:.2} {}\n", one.at, one.game, one.step, one.share, one.list, one.cost, one.late, one.faces)).collect();
            std::fs::write(folder.join("log.txt"), lines).map_err(|e| e.to_string())?;
        }
        println!("the game: {} frames late by more than a frame, {} longer than 10 ms, the longest {:.1} ms", seen.late, seen.slow, seen.longest);
        seen.told.iter().for_each(|told| println!("{told}"));
        if let Some(ours) = ours.filter(|ours| !plain && !smooth && ours.pixels.len() == theirs.pixels.len()) {
            let (mean, strong) = unlike(&ours, &theirs);
            println!("the last picture, on the screen and by the processor: {mean:.3} of 255 apart in the mean, {strong} of {} dots by more than 64", ours.pixels.len());
            if let Some(folder) = &show {
                keep(&folder.join(format!("live-{from}-gl.png")), &ours)?;
                keep(&folder.join(format!("live-{from}-cpu.png")), &theirs)?;
            }
        }
        if covered.is_none() { Err("the live view never came up".into()) } else { Ok(()) }
    })
}
