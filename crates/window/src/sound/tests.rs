use super::device::planted;
use super::*;
use std::sync::atomic::AtomicU32;
use std::sync::Mutex;
use windows_sys::Win32::Media::Audio::{eCapture, eCommunications, eConsole, eRender, AUDCLNT_E_DEVICE_INVALIDATED};

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
const NOT_FOUND: i32 = 0x80070490_u32 as i32;
const LOUD: i16 = 12_000;

struct Fake {
    began: Instant,
    given: usize,
    dry: usize,
    wakes: Duration,
    stands_at: Option<usize>,
    lost_at: Option<Duration>,
    hangs_at: Option<Duration>,
}

impl Fake {
    fn new() -> Self {
        Self { began: Instant::now(), given: QUEUE * PAIRS, dry: 0, wakes: Duration::ZERO, stands_at: None, lost_at: None, hangs_at: None }
    }
}

impl Ear for Fake {
    fn pass(&self) -> usize {
        PAIRS
    }

    fn queued(&mut self) -> Result<usize, i32> {
        let since = self.began.elapsed();
        if self.lost_at.is_some_and(|at| since >= at) {
            return Err(AUDCLNT_E_DEVICE_INVALIDATED);
        }
        if self.hangs_at.is_some_and(|at| since >= at) {
            thread::sleep(Duration::from_secs(3600));
        }
        let passed = (since.saturating_sub(self.wakes).as_millis() as usize / FRAME_MS as usize * PAIRS).min(self.stands_at.unwrap_or(usize::MAX));
        self.dry = self.dry.max(passed.saturating_sub(self.given));
        Ok(self.given + self.dry - passed)
    }

    fn give(&mut self, block: Option<&Block>) -> Result<(), i32> {
        assert!(block.is_none(), "a sound left the program in a test");
        self.given += PAIRS;
        Ok(())
    }

    fn behind(&mut self) -> Result<f64, i32> {
        Ok(0.0)
    }
}

struct Lost {
    ear: device::Voice,
    at: Option<Instant>,
}

impl Ear for Lost {
    fn pass(&self) -> usize {
        self.ear.pass()
    }

    fn queued(&mut self) -> Result<usize, i32> {
        if self.at.is_some_and(|at| Instant::now() >= at) { Err(AUDCLNT_E_DEVICE_INVALIDATED) } else { self.ear.queued() }
    }

    fn give(&mut self, block: Option<&Block>) -> Result<(), i32> {
        assert!(block.is_none(), "a sound left the program in a test");
        self.ear.give(Some(&[0; SAMPLES]))
    }

    fn behind(&mut self) -> Result<f64, i32> {
        self.ear.behind()
    }
}

struct Played {
    blocks: usize,
    longest: Duration,
    silent: Duration,
}

fn game(speaker: &mut Speaker, lasts: Duration, mut each: impl FnMut(Duration)) -> Played {
    let (began, mut last) = (Instant::now(), Instant::now());
    let mut played = Played { blocks: 0, longest: Duration::ZERO, silent: Duration::ZERO };
    let mut heard = began;
    while began.elapsed() < lasts {
        each(began.elapsed());
        while speaker.ready() {
            speaker.play([1; SAMPLES]).unwrap();
            played.blocks += 1;
            played.longest = played.longest.max(last.elapsed());
            last = Instant::now();
            if !speaker.alone {
                played.silent = played.silent.max(heard.elapsed());
                heard = last;
            }
        }
        thread::sleep(LOOK);
    }
    played.silent = played.silent.max(heard.elapsed());
    played
}

fn right_pace(what: &str, played: &Played, lasts: Duration) {
    let due = lasts.as_millis() as usize / FRAME_MS as usize;
    println!("{what}: {} blocks for {due}, at most {:.0} ms between two, without the device at most {:.0} ms", played.blocks,
        played.longest.as_secs_f64() * 1000.0, played.silent.as_secs_f64() * 1000.0);
    assert!(played.blocks + 14 >= due && played.blocks <= due + 14, "{what}: the game ran at another pace");
    assert!(played.longest <= PATIENCE + Duration::from_millis(60), "{what}: the game stood still");
}

fn closed(speaker: Speaker) {
    let since = Instant::now();
    drop(speaker);
    assert!(since.elapsed() < CLOSING + Duration::from_millis(60), "closing waits for the device");
}

fn opened(speaker: &Speaker) -> usize {
    speaker.line.opened.load(Ordering::Acquire)
}

fn handles() -> u32 {
    let mut many = 0;
    unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut many) };
    many
}

#[test]
fn the_game_goes_on_whatever_the_device_does() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let _timer = Timer::start().unwrap();
    priority();
    let lasts = Duration::from_millis(2500);

    let mut speaker = Speaker::open(None, true, || Ok::<_, i32>(Fake::new())).unwrap();
    let played = game(&mut speaker, lasts, |_| ());
    right_pace("a good device", &played, lasts);
    assert!(played.silent < Duration::from_millis(60));
    closed(speaker);

    let mut speaker = Speaker::open(None, true, || Err::<Fake, i32>(NOT_FOUND)).unwrap();
    let played = game(&mut speaker, lasts, |_| ());
    right_pace("no device at all", &played, lasts);
    assert!(played.silent >= lasts - Duration::from_millis(5));
    closed(speaker);

    let since = Instant::now();
    let mut speaker = Speaker::open(None, true, || { thread::sleep(Duration::from_secs(3600)); Err::<Fake, i32>(NOT_FOUND) }).unwrap();
    assert!(since.elapsed() < OPENING + Duration::from_millis(60), "opening waits for the service");
    let played = game(&mut speaker, lasts, |_| ());
    right_pace("a service that never answers", &played, lasts);
    closed(speaker);

    let slow = || {
        thread::sleep(OPENING + Duration::from_millis(500));
        Ok::<_, i32>(Fake::new())
    };
    let mut speaker = Speaker::open(None, true, slow).unwrap();
    let played = game(&mut speaker, lasts, |_| ());
    right_pace("a device that takes 1.5 s to open", &played, lasts);
    assert!(!speaker.alone && played.silent < Duration::from_millis(700));
    closed(speaker);

    let mut speaker = Speaker::open(None, true, || Ok::<_, i32>(Fake { hangs_at: Some(Duration::from_secs(1)), ..Fake::new() })).unwrap();
    let played = game(&mut speaker, lasts, |_| ());
    right_pace("a device whose call never comes back", &played, lasts);
    closed(speaker);

    let turn = AtomicU32::new(0);
    let mut speaker = Speaker::open(None, true, move || {
        let first = turn.fetch_add(1, Ordering::Relaxed) == 0;
        Ok::<_, i32>(Fake { stands_at: first.then_some(60 * PAIRS), ..Fake::new() })
    })
    .unwrap();
    let played = game(&mut speaker, lasts, |_| ());
    right_pace("a device that stands still without a word", &played, lasts);
    assert!(opened(&speaker) == 2 && played.silent < STANDING + Duration::from_millis(300));
    closed(speaker);

    let lasts = Duration::from_millis(4000);
    let mut speaker = Speaker::open(None, true, || Ok::<_, i32>(Fake { wakes: Duration::from_millis(1500), ..Fake::new() })).unwrap();
    let played = game(&mut speaker, lasts, |_| ());
    right_pace("a device that needs 1.5 s to wake", &played, lasts);
    assert!(opened(&speaker) == 2 && !speaker.alone, "a slow device is opened anew for ever");
    closed(speaker);
}

#[test]
fn the_check_catches_a_gap_a_changed_sample_and_a_lost_block() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let _timer = Timer::start().unwrap();
    priority();
    let turn = |speaker: &mut Speaker, lasts: u64, made: i16| {
        let began = Instant::now();
        while began.elapsed() < Duration::from_millis(lasts) {
            while speaker.ready() {
                speaker.made.extend([made; SAMPLES]);
                speaker.play([1; SAMPLES])?;
            }
            thread::sleep(LOOK);
        }
        let m = speaker.meter.as_ref().unwrap();
        Ok::<_, String>((m.caught, m.empty, m.ours, m.lost))
    };
    planted::fresh(PAIRS);
    let mut speaker = Speaker::open(Some(1), false, planted::open).unwrap();
    assert_eq!(turn(&mut speaker, 1500, 1), Ok((true, 0, 0, 0)), "a good run has no gap");
    let mut delays = speaker.meter.as_ref().unwrap().delays[2 * BLOCKS..].to_vec();
    delays.sort_by(f64::total_cmp);
    let middle = delays[delays.len() / 2];
    println!("from the game to the ear {middle:.1} ms, at most {:.1}", delays[delays.len() - 1]);
    assert!((65.0..85.0).contains(&middle));
    thread::sleep(Duration::from_millis(95));
    assert_eq!(turn(&mut speaker, 200, 1), Ok((true, 1, 1, 0)), "95 ms without a block empty the queue");
    assert_eq!(turn(&mut speaker, 200, 2), Err(format!("{PAIRS} stereo pairs differ from machine audio before mute")));

    let mut speaker = Speaker::open(Some(1), false, || Ok::<_, i32>(Fake { stands_at: Some(200 * PAIRS), ..Fake::new() })).unwrap();
    let (caught, .., lost) = turn(&mut speaker, 2500, 1).unwrap();
    assert!(caught && lost > 20 && speaker.finish().is_err(), "blocks that never reached the device");

    let slow = || {
        thread::sleep(OPENING + Duration::from_millis(500));
        Ok::<_, i32>(Fake::new())
    };
    assert!(Speaker::open(Some(1), false, slow).is_ok(), "the check waits for a slow service");

    let refused = Speaker::open(Some(1), false, || Err::<Fake, i32>(NOT_FOUND)).err();
    assert_eq!(refused.as_deref(), Some("cannot open the sound device (0x80070490)"));
}

#[test]
#[ignore = "opens the real sound device"]
fn the_sound_follows_the_device() {
    if device::Voice::open().is_err() {
        println!("no sound device on this PC, nothing to follow");
        return;
    }
    follows(device::Voice::open);
}

#[test]
fn the_sound_follows_a_planted_device() {
    follows(planted::open);
}

fn follows(open: fn() -> Result<device::Voice, i32>) {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let _timer = Timer::start().unwrap();
    planted::fresh(PAIRS);
    priority();
    let turn = AtomicU32::new(0);
    let away = Arc::new(AtomicBool::new(false));
    let gone = away.clone();
    let mut speaker = Speaker::open(None, true, move || {
        if gone.load(Ordering::Acquire) {
            return Err(NOT_FOUND);
        }
        let first = turn.fetch_add(1, Ordering::Relaxed) == 0;
        Ok(Lost { ear: open()?, at: first.then(|| Instant::now() + Duration::from_millis(1000)) })
    })
    .unwrap();

    let lasts = Duration::from_millis(2000);
    let played = game(&mut speaker, lasts, |_| ());
    right_pace("the device is lost", &played, lasts);
    assert_eq!(speaker.line.why.load(Ordering::Acquire), AUDCLNT_E_DEVICE_INVALIDATED);
    assert!(opened(&speaker) == 2 && played.silent < Duration::from_secs(1));

    let mut said = false;
    let played = game(&mut speaker, lasts, |at| {
        if at > Duration::from_millis(500) && !std::mem::replace(&mut said, true) {
            device::windows_says_the_default_changed(eCapture, eConsole);
            device::windows_says_the_default_changed(eRender, eCommunications);
            device::windows_says_the_default_changed(eRender, eConsole);
        }
    });
    right_pace("the default device changes", &played, lasts);
    assert!(opened(&speaker) == 3 && played.silent < Duration::from_secs(1));

    let mut said = false;
    let played = game(&mut speaker, Duration::from_millis(3000), |at| {
        away.store((500..1500).contains(&at.as_millis()), Ordering::Release);
        if at > Duration::from_millis(600) && !std::mem::replace(&mut said, true) {
            device::windows_says_the_default_changed(eRender, eConsole);
        }
    });
    right_pace("the last device goes and comes back after 0.9 s", &played, Duration::from_millis(3000));
    assert!(opened(&speaker) == 4 && played.silent < Duration::from_millis(1900) && !speaker.alone);
    closed(speaker);
    assert_eq!(planted::left(), (0, 0, 0));
}

#[test]
fn a_change_during_the_opening_is_not_missed() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let _timer = Timer::start().unwrap();
    priority();
    let turn = AtomicU32::new(0);
    let mut speaker = Speaker::open(None, true, move || {
        if turn.fetch_add(1, Ordering::Relaxed) == 0 {
            device::windows_says_the_default_changed(eRender, eConsole);
        }
        Ok::<_, i32>(Fake::new())
    })
    .unwrap();
    game(&mut speaker, Duration::from_millis(300), |_| ());
    assert_eq!(opened(&speaker), 2);
}

#[test]
#[ignore = "opens the real sound device"]
fn a_hundred_devices_leave_nothing_behind() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let _timer = Timer::start().unwrap();
    priority();
    if device::Voice::open().is_err() {
        println!("no sound device on this PC, nothing to give back");
        return;
    }
    let turn = AtomicU32::new(0);
    let mut speaker = Speaker::open(None, true, move || {
        let is_lost = turn.fetch_add(1, Ordering::Relaxed) % 2 == 0;
        Ok(Lost { ear: device::Voice::open()?, at: is_lost.then(|| Instant::now() + Duration::from_millis(90)) })
    })
    .unwrap();
    let mut change = |many: usize| {
        let to = opened(&speaker) + many;
        while opened(&speaker) < to {
            game(&mut speaker, Duration::from_millis(100), |_| ());
            device::windows_says_the_default_changed(eRender, eConsole);
            game(&mut speaker, Duration::from_millis(60), |_| ());
        }
        handles()
    };
    let (first, last) = (change(10), change(100));
    println!("{first} handles after 10 devices, {last} after a hundred more");
    assert!(last <= first + 8, "handles are not given back");
    drop(speaker);
    println!("{} handles after closing", handles());
}

#[test]
fn an_opening_that_fails_gives_everything_back() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut refused = 0;
    let mut is_open = false;
    while !is_open {
        refused += 1;
        planted::fresh(PAIRS);
        planted::windows().refused = refused;
        let voice = planted::open();
        is_open = voice.is_ok();
        drop(voice);
        assert_eq!(planted::left(), (0, 0, 0), "after call {refused} was refused");
    }
    println!("{} calls open a device, each refused once", refused - 1);
    assert!(refused > 10);
}

#[test]
fn a_hundred_planted_devices_leave_nothing_behind() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let _timer = Timer::start().unwrap();
    priority();
    planted::fresh(PAIRS);
    let speaker = Speaker::open(None, true, planted::open).unwrap();
    let mut before = 0;
    for turn in 0..110 {
        if turn == 10 {
            before = handles();
        }
        let since = Instant::now();
        planted::windows().lost = turn % 2 == 0;
        thread::sleep(Duration::from_millis(5));
        planted::windows().lost = false;
        device::windows_says_the_default_changed(eRender, eConsole);
        while opened(&speaker) < turn + 2 {
            assert!(since.elapsed() < Duration::from_secs(1), "device {turn} was not followed");
            thread::sleep(LOOK);
        }
        assert_eq!(planted::left(), (4, 1, 1), "at device {turn}");
    }
    println!("{before} handles after 10 devices, {} after a hundred more", handles());
    assert!(handles() <= before + 2, "handles are not given back");
    closed(speaker);
    assert_eq!(planted::left(), (0, 0, 0));
}

#[test]
fn a_device_lost_while_the_window_closes_holds_nothing_up() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let _timer = Timer::start().unwrap();
    priority();
    for turn in 0..24 {
        planted::fresh(PAIRS);
        let mut speaker = Speaker::open(None, true, planted::open).unwrap();
        game(&mut speaker, Duration::from_millis(30), |_| ());
        planted::windows().lost = true;
        thread::sleep(Duration::from_micros(turn * 250));
        let since = Instant::now();
        closed(speaker);
        assert!(since.elapsed() < Duration::from_millis(60) && planted::left() == (0, 0, 0), "turn {turn}");
    }

    planted::fresh(PAIRS);
    let turn = AtomicU32::new(0);
    let mut speaker = Speaker::open(None, true, move || {
        if turn.fetch_add(1, Ordering::Relaxed) > 0 {
            thread::sleep(Duration::from_secs(3600));
        }
        planted::open()
    })
    .unwrap();
    planted::windows().lost = true;
    device::windows_says_the_default_changed(eRender, eConsole);
    let played = game(&mut speaker, Duration::from_millis(300), |_| ());
    right_pace("lost, and the service does not answer again", &played, Duration::from_millis(300));
    closed(speaker);
    assert_eq!(planted::left(), (0, 0, 0));

    planted::fresh(PAIRS);
    let mut speaker = Speaker::open(None, true, planted::open).unwrap();
    game(&mut speaker, Duration::from_millis(30), |_| ());
    planted::windows().stuck = true;
    closed(speaker);
}

#[test]
fn a_fault_of_the_game_gives_the_device_back() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let _timer = Timer::start().unwrap();
    priority();
    planted::fresh(PAIRS);
    let playing = thread::spawn(|| {
        priority();
        let mut speaker = Speaker::open(None, true, planted::open).unwrap();
        game(&mut speaker, Duration::from_millis(50), |_| ());
        assert_eq!(planted::left(), (4, 1, 1));
        panic!("a planted fault of the game");
    });
    assert!(playing.join().unwrap_err().is::<&str>());
    assert_eq!(planted::left(), (0, 0, 0));
}

#[test]
fn a_game_that_stands_still_is_heard_without_a_click_and_without_an_old_block() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let _timer = Timer::start().unwrap();
    priority();
    let stands: [&[u64]; 2] = [&[0, 40, 70, 80, 85, 90, 95, 100, 130, 250, 600], &[0, 20, 20]];
    for (pass, stands, gaps_due) in [(PAIRS, stands[0], 6..=9), (448, stands[0], 6..=9), (2 * PAIRS, stands[0], 6..=9), (128, stands[0], 6..=9), (PAIRS, stands[1], 0..=0), (5 * PAIRS, stands[1], 0..=0)] {
        planted::fresh(pass);
        let mut speaker = Speaker::open(None, false, planted::open).unwrap();
        let mut number = 0;
        for stand in stands {
            thread::sleep(Duration::from_millis(*stand));
            let since = Instant::now();
            while since.elapsed() < Duration::from_millis(150) {
                while speaker.ready() {
                    number += 1;
                    speaker.play(std::array::from_fn(|i| [LOUD, number][i % 2])).unwrap();
                }
                thread::sleep(LOOK);
            }
        }
        let heard = std::mem::take(&mut planted::windows().heard);
        closed(speaker);
        let step = heard.windows(2).map(|two| two[0][0].abs_diff(two[1][0])).max().unwrap();
        let loud: Vec<i16> = heard.iter().filter(|pair| pair[0] == LOUD).map(|pair| pair[1]).collect();
        let gaps = heard.windows(2).filter(|two| two[0][0] != 0 && two[1][0] == 0).count();
        println!("{pass} pairs at once: {gaps} gaps in {} blocks, the largest step {step} of {LOUD}", loud.last().unwrap());
        assert!(step as usize <= LOUD as usize / RAMP + 1, "a click");
        assert!(loud.windows(2).all(|two| two[1] == two[0] || two[1] == two[0] + 1), "an old block again, or one left out");
        assert!(gaps_due.contains(&gaps), "{gaps} gaps, due {gaps_due:?}");
    }
}

#[test]
fn windows_gets_the_samples_of_the_game_and_nothing_when_muted() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let _timer = Timer::start().unwrap();
    priority();
    let block: Block = std::array::from_fn(|i| i as i16 * 37 - 16_000);
    planted::fresh(PAIRS);
    let mut voice = planted::open().unwrap();
    voice.give(Some(&block)).unwrap();
    voice.give(None).unwrap();
    let w = planted::windows();
    let given: Vec<i16> = w.heard.iter().chain(&w.queue).flatten().copied().collect();
    drop(w);
    assert_eq!(given, [vec![0; QUEUE * SAMPLES], block.to_vec(), vec![0; SAMPLES]].concat());
    drop(voice);

    for mute in [false, true] {
        planted::fresh(PAIRS);
        let mut speaker = Speaker::open(None, mute, planted::open).unwrap();
        game(&mut speaker, Duration::from_millis(200), |_| ());
        let heard = std::mem::take(&mut planted::windows().heard);
        closed(speaker);
        assert_eq!(heard.iter().any(|pair| *pair != [0; 2]), !mute);
    }
}
