use super::*;
use std::collections::VecDeque;
use std::ptr::from_mut;
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::thread::sleep;
use std::time::{Duration, Instant};

pub struct Windows {
    pub alive: usize,
    pub listening: usize,
    pub running: usize,
    pub calls: usize,
    pub refused: usize,
    pub lost: bool,
    pub stuck: bool,
    pub heard: Vec<[i16; 2]>,
    pub queue: VecDeque<[i16; 2]>,
    room: Vec<[i16; 2]>,
    pass: usize,
    passes: usize,
    played: u64,
    began: Instant,
}

#[repr(C)]
struct Thing {
    table: *const *const c_void,
    calls: [*const c_void; 15],
}

static WINDOWS: LazyLock<Mutex<Windows>> = LazyLock::new(|| Mutex::new(Windows::new(PAIRS)));

pub fn windows() -> MutexGuard<'static, Windows> {
    WINDOWS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn fresh(pass: usize) {
    *windows() = Windows::new(pass);
}

pub fn left() -> (usize, usize, usize) {
    let w = windows();
    (w.alive, w.listening, w.running)
}

pub fn open() -> Result<Voice, i32> {
    let apartment = Apartment::enter()?;
    let all = com(|to| answer(|| thing(&[(4, endpoint as _), (6, listen as _), (7, unlisten as _)], to)))?;
    Voice::on(apartment, Devices::of(all)?)
}

impl Windows {
    fn new(pass: usize) -> Self {
        Self {
            alive: 0,
            listening: 0,
            running: 0,
            calls: 0,
            refused: 0,
            lost: false,
            stuck: false,
            heard: Vec::new(),
            queue: VecDeque::new(),
            room: Vec::new(),
            pass,
            passes: 0,
            played: 0,
            began: Instant::now(),
        }
    }

    fn turn(&mut self) -> &mut Self {
        let due = (self.began.elapsed().as_secs_f64() * SOUND_RATE as f64) as usize / self.pass;
        while self.running > 0 && self.passes < due {
            self.passes += 1;
            for _ in 0..self.pass {
                let pair = self.queue.pop_front();
                self.played += u64::from(pair.is_some());
                self.heard.push(pair.unwrap_or_default());
            }
        }
        self
    }
}

fn thing(calls: &[(usize, *const c_void)], to: *mut *mut c_void) {
    let mut all = [missing as *const c_void; 15];
    all[2] = release as *const c_void;
    calls.iter().for_each(|(at, call)| all[*at] = *call);
    let made = Box::leak(Box::new(Thing { table: null(), calls: all }));
    made.table = made.calls.as_ptr();
    windows().alive += 1;
    unsafe { *to = from_mut(made).cast() };
}

fn answer(work: impl FnOnce()) -> i32 {
    let mut w = windows();
    w.calls += 1;
    let is_refused = w.lost || w.calls == w.refused;
    drop(w);
    if is_refused {
        return AUDCLNT_E_DEVICE_INVALIDATED;
    }
    work();
    0
}

extern "system" fn missing(_: *mut c_void) -> i32 {
    panic!("a call into Windows that nobody planted")
}

extern "system" fn release(this: *mut c_void) -> u32 {
    drop(unsafe { Box::from_raw(this.cast::<Thing>()) });
    windows().alive -= 1;
    0
}

extern "system" fn endpoint(_: *mut c_void, flow: i32, role: i32, to: *mut *mut c_void) -> i32 {
    assert_eq!((flow, role), (eRender, eConsole));
    answer(|| thing(&[(3, activate as _)], to))
}

extern "system" fn listen(_: *mut c_void, who: *mut c_void) -> i32 {
    assert_eq!(who, listener());
    answer(|| windows().listening += 1)
}

extern "system" fn unlisten(_: *mut c_void, who: *mut c_void) -> i32 {
    assert_eq!(who, listener());
    windows().listening -= 1;
    0
}

extern "system" fn activate(_: *mut c_void, _: *const GUID, _: u32, _: *const c_void, to: *mut *mut c_void) -> i32 {
    let calls: [(usize, *const c_void); 6] = [(3, initialize as _), (6, padding as _), (9, period as _), (10, start as _), (11, stop as _), (14, service as _)];
    answer(|| thing(&calls, to))
}

extern "system" fn initialize(_: *mut c_void, mode: i32, _: u32, room: i64, every: i64, format: *const WAVEFORMATEX, _: *const GUID) -> i32 {
    let format = unsafe { *format };
    let (rate, channels, bits) = (format.nSamplesPerSec, format.nChannels, format.wBitsPerSample);
    assert_eq!((mode, room, every, rate as usize, channels, bits), (AUDCLNT_SHAREMODE_SHARED, ROOM, 0, SOUND_RATE, 2, 16));
    answer(|| ())
}

extern "system" fn padding(_: *mut c_void, to: *mut u32) -> i32 {
    answer(|| unsafe { *to = windows().turn().queue.len() as u32 })
}

extern "system" fn period(_: *mut c_void, to: *mut i64, _: *mut i64) -> i32 {
    answer(|| unsafe { *to = (windows().pass * 10_000_000 / SOUND_RATE) as i64 })
}

extern "system" fn start(_: *mut c_void) -> i32 {
    answer(|| {
        let mut w = windows();
        w.running += 1;
        (w.began, w.passes, w.played) = (Instant::now(), 0, 0);
    })
}

extern "system" fn stop(_: *mut c_void) -> i32 {
    if windows().stuck {
        sleep(Duration::from_secs(3600));
    }
    let mut w = windows();
    w.running = 0;
    w.queue.clear();
    0
}

extern "system" fn service(_: *mut c_void, wanted: *const GUID, to: *mut *mut c_void) -> i32 {
    let is_render = unsafe { (*wanted).data1 } == RENDER.data1;
    let calls: [(usize, *const c_void); 2] = if is_render { [(3, room as _), (4, done as _)] } else { [(3, beats as _), (4, position as _)] };
    answer(|| thing(&calls, to))
}

extern "system" fn room(_: *mut c_void, pairs: u32, to: *mut *mut i16) -> i32 {
    answer(|| {
        let mut w = windows();
        assert!(w.turn().queue.len() + pairs as usize <= 2 * QUEUE * PAIRS, "more than Windows has room for");
        w.room = vec![[-7; 2]; pairs as usize];
        unsafe { *to = w.room.as_mut_ptr().cast() };
    })
}

extern "system" fn done(_: *mut c_void, pairs: u32, how: u32) -> i32 {
    answer(|| {
        let mut w = windows();
        let room = std::mem::take(&mut w.turn().room);
        assert_eq!(room.len(), pairs as usize);
        let is_silent = how & AUDCLNT_BUFFERFLAGS_SILENT as u32 != 0;
        w.queue.extend(room.iter().map(|pair| if is_silent { [0; 2] } else { *pair }));
    })
}

extern "system" fn beats(_: *mut c_void, to: *mut u64) -> i32 {
    answer(|| unsafe { *to = SOUND_RATE as u64 })
}

extern "system" fn position(_: *mut c_void, to: *mut u64, _: *mut u64) -> i32 {
    answer(|| unsafe { *to = windows().turn().played })
}
