use crate::ResultCode;
use game::Game;
use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

const STOPPED: &str = "The game has stopped";
const PATIENCE: Duration = Duration::from_secs(20);

pub fn fault(what: Box<dyn Any + Send>) -> String {
    let told = what.downcast_ref::<String>().map(String::as_str).or(what.downcast_ref::<&str>().copied());
    format!("a fault in this program ({})", told.unwrap_or("without a word"))
}

pub fn caught(work: impl FnOnce() -> ResultCode) -> ResultCode {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|what| Err(fault(what)))
}

fn stopped(why: &str, kept: bool) -> String {
    let next = if kept { "Your place is kept: start the game again and you go on from here." } else { "Start the game again: you go on from the place that was kept last." };
    format!("{STOPPED}: {why}.\n\n{next}")
}

pub fn both<T>(window: ResultCode, game: Result<T, String>, played: bool) -> Result<T, String> {
    let kept = game.is_ok();
    window.and(game).map_err(|why| if played { stopped(&why, kept) } else { why })
}

pub fn told(why: &str) -> String {
    if why.starts_with(STOPPED) { why.into() } else { format!("The game could not start: {why}") }
}

pub fn wait(game: &Game, played: bool, is_over: impl Fn() -> bool, mut meanwhile: impl FnMut()) {
    let since = Instant::now();
    while !is_over() {
        meanwhile();
        std::thread::sleep(Duration::from_millis(1));
        if played && since.elapsed() >= PATIENCE {
            let why = stopped("it did not close by itself", false);
            eprintln!("{why}");
            let _ = game::write(&game.out.join("error.txt"), why.as_bytes());
            crate::fail(&why);
            unsafe { TerminateProcess(GetCurrentProcess(), 1) };
        }
    }
}
