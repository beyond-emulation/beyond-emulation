use machine::{FRAME_MS, SOUND_RATE};
use std::cell::UnsafeCell;
use std::collections::VecDeque;
use std::path::Path;
use std::ptr::{addr_of, null_mut, read_volatile};
use std::sync::mpsc::{channel, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::Media::Audio::*;
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::System::Threading::*;

const PERIOD: Duration = Duration::from_millis(FRAME_MS);
const SAMPLES: usize = SOUND_RATE * FRAME_MS as usize / 1000 * 2;
const BLOCKS: usize = 10;
type Block = [i16; SAMPLES];
const BYTES: u32 = size_of::<Block>() as u32;
const HEADER: u32 = size_of::<WAVEHDR>() as u32;
const CORE_TIMES: i32 = 8;
const CLASS: &str = "Games";

pub struct Timer;

impl Timer {
    pub fn start() -> Result<Self, String> {
        if unsafe { timeBeginPeriod(1) } != 0 {
            return Err("cannot start the millisecond timer".into());
        }
        Ok(Self)
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        unsafe { timeEndPeriod(1) };
    }
}

pub fn priority() {
    let class: Vec<u16> = CLASS.encode_utf16().chain([0]).collect();
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        AvSetMmThreadCharacteristicsW(class.as_ptr(), &mut 0);
    }
}

struct Speaker {
    device: HWAVEOUT,
    samples: Box<[Block]>,
    headers: Vec<UnsafeCell<WAVEHDR>>,
    written: usize,
    mute: bool,
    meter: Option<Meter>,
    made: VecDeque<i16>,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Core {
    idle: i64,
    kernel: i64,
    user: i64,
    reserved: [i64; 2],
    interrupts: u32,
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: i32, to: *mut Core, bytes: u32, got: *mut u32) -> i32;
}

fn cores() -> Result<Vec<Core>, String> {
    let (mut all, mut got) = ([Core::default(); 64], 0);
    if unsafe { NtQuerySystemInformation(CORE_TIMES, all.as_mut_ptr(), size_of_val(&all) as u32, &mut got) } < 0 {
        return Err("cannot measure processor load".into());
    }
    Ok(all[..got as usize / size_of::<Core>()].to_vec())
}

pub fn allowed() -> Result<usize, String> {
    let (mut mine, mut all) = (0, 0);
    if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut mine, &mut all) } == 0 {
        return Err("cannot tell which cores this program may use".into());
    }
    Ok(mine)
}

fn load(before: &[Core], now: &[Core], mask: usize) -> (f64, Vec<usize>) {
    let ours: Vec<usize> = (0..now.len().min(before.len())).filter(|core| mask >> core & 1 != 0).collect();
    let (idle, total) = ours.iter().fold((0, 0), |(idle, total), &core| {
        let (was, is) = (before[core], now[core]);
        (idle + is.idle - was.idle, total + is.kernel + is.user - was.kernel - was.user)
    });
    (100.0 * (1.0 - idle as f64 / total.max(1) as f64), ours)
}

struct Meter {
    start: Instant,
    last: Instant,
    load: Vec<Core>,
    caught: bool,
    empty: usize,
    ours: usize,
    longest: Duration,
    nonzero: usize,
    source_nonzero: usize,
    different: usize,
    queued: [(usize, usize, usize); BLOCKS],
    seconds: usize,
}

impl Meter {
    fn new(seconds: usize) -> Result<Self, String> {
        Ok(Self {
            seconds,
            start: Instant::now(),
            last: Instant::now(),
            load: cores()?,
            caught: false,
            empty: 0,
            ours: 0,
            longest: Duration::ZERO,
            nonzero: 0,
            source_nonzero: 0,
            different: 0,
            queued: [(0, 0, 0); BLOCKS],
        })
    }

    fn compare(&mut self, at: usize, source: &[i16], block: &Block) -> Result<(), String> {
        let (made, sent, changed) = self.queued[at];
        self.source_nonzero += made;
        self.nonzero += sent;
        self.different += changed;
        let mut bytes = [0u8; SAMPLES * 2];
        for (pair, value) in bytes.chunks_exact_mut(2).zip(block) {
            pair.copy_from_slice(&value.to_le_bytes());
        }
        let nonzero = |samples: &[i16]| samples.chunks_exact(2).filter(|p| p[0] != 0 || p[1] != 0).count();
        self.queued[at] = (nonzero(source), nonzero(block), different(source, &bytes));
        if self.queued[at].2 != 0 {
            return Err(format!(
                "{} stereo pairs differ from machine audio before mute",
                self.queued[at].2
            ));
        }
        Ok(())
    }

    fn report(&self, written: usize) -> Result<(), String> {
        let (busy, ours) = load(&self.load, &cores()?, allowed()?);
        let elapsed = self.start.elapsed().as_secs_f64();
        let pairs = written.saturating_sub(2 * BLOCKS) * SAMPLES / 2;
        let pass = self.caught
            && self.empty == 0
            && self.nonzero > 0
            && self.nonzero == self.source_nonzero
            && self.different == 0
            && elapsed >= self.seconds as f64
            && pairs >= SOUND_RATE * self.seconds
            && busy >= 95.0;
        println!("{} waveOut {:.3} s, {} stereo pairs drained, {} nonzero pairs before mute, {} gaps, longest write interval {:.1} ms, CPU {:.2}% over the {} cores this program may use {:?}, zero output gain",
            if pass { "PASS" } else { "FAIL" }, elapsed, pairs, self.nonzero, self.empty, self.longest.as_secs_f64()*1000., busy, ours.len(), ours);
        println!("The device stood still for {:.0} ms in all; at {} of the {} gaps our own queue was empty",
            (elapsed - pairs as f64 / SOUND_RATE as f64) * 1000., self.ours, self.empty);
        println!("Compared {pairs} drained stereo pairs, {} nonzero from machine, {} different at playback before mute, no nonzero device samples",
            self.source_nonzero, self.different);
        if pass {
            Ok(())
        } else {
            Err("live sound check failed".into())
        }
    }
}

impl Speaker {
    fn open(measure: Option<usize>, mute: bool) -> Result<Self, String> {
        let format = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 2,
            nSamplesPerSec: SOUND_RATE as u32,
            nAvgBytesPerSec: SOUND_RATE as u32 * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut device = null_mut();
        let code = unsafe { waveOutOpen(&mut device, WAVE_MAPPER, &format, 0, 0, 0) };
        if code != 0 {
            return Err(format!("cannot open the sound device ({code})"));
        }
        let mut s = Self {
            device,
            samples: vec![[0; SAMPLES]; BLOCKS].into_boxed_slice(),
            headers: Vec::with_capacity(BLOCKS),
            written: 0,
            mute: mute || crate::view::hidden() || measure.is_some(),
            meter: None,
            made: VecDeque::new(),
        };
        if let Some(seconds) = measure {
            if different(&[1, 0], &[0; 4]) != 1 || different(&[1, 0], &[]) != 1 || different(&[1, 0], &[1, 0, 0, 0]) != 0 {
                return Err("planted live sound change or omission missed".into());
            }
            println!("CAUGHT changed and omitted stereo pair, one difference each");
            s.meter = Some(Meter::new(seconds)?);
        }
        for block in &mut s.samples {
            s.headers.push(UnsafeCell::new(WAVEHDR {
                lpData: block.as_mut_ptr().cast(),
                dwBufferLength: BYTES,
                ..Default::default()
            }));
            let code = unsafe { waveOutPrepareHeader(device, s.headers.last().unwrap().get(), HEADER) };
            if code != 0 {
                s.headers.pop();
                return Err(format!("cannot prepare the sound buffer ({code})"));
            }
        }
        Ok(s)
    }

    fn ready(&self) -> bool {
        let ptr = self.headers[self.written % BLOCKS].get();
        self.written < BLOCKS || unsafe { read_volatile(addr_of!((*ptr).dwFlags).cast::<u8>()) & WHDR_DONE as u8 != 0 }
    }

    fn play(&mut self, block: Block) -> Result<(), String> {
        let at = self.written % BLOCKS;
        if let Some(m) = &mut self.meter {
            if self.made.len() < SAMPLES {
                return Err("playback outran machine samples".into());
            }
            if self.written == BLOCKS {
                thread::sleep(PERIOD * (BLOCKS as u32 + 40));
            }
            if self.written >= BLOCKS {
                let ptr = self.headers[(at + BLOCKS - 1) % BLOCKS].get();
                let drained = unsafe { read_volatile(addr_of!((*ptr).dwFlags).cast::<u8>()) & WHDR_DONE as u8 != 0 };
                let span = m.last.elapsed();
                m.longest = m.longest.max(span);
                m.empty += usize::from(drained || span > PERIOD * BLOCKS as u32);
                m.ours += usize::from(drained);
                if self.written == BLOCKS {
                    if !drained || m.empty == 0 {
                        return Err("planted waveOut starvation missed".into());
                    }
                    println!(
                        "CAUGHT sound starvation, all {BLOCKS} buffers empty after {:.1} ms",
                        span.as_secs_f64() * 1000.
                    );
                    *m = Meter::new(m.seconds)?;
                    m.caught = true;
                }
                let source = &self.made.make_contiguous()[..SAMPLES];
                m.compare(at, source, &block)?;
            }
            self.made.drain(..SAMPLES);
            m.last = Instant::now();
        }
        self.samples[at] = if self.mute { [0; SAMPLES] } else { block };
        if self.meter.is_some() && self.samples[at].iter().any(|&v| v != 0) {
            return Err("refusing nonzero samples on the live test device".into());
        }
        let code = unsafe { waveOutWrite(self.device, self.headers[at].get(), HEADER) };
        if code != 0 {
            return Err(format!("sound output failed ({code})"));
        }
        self.written += 1;
        Ok(())
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.device);
            for header in &self.headers {
                waveOutUnprepareHeader(self.device, header.get(), HEADER);
            }
            waveOutClose(self.device);
        }
    }
}

struct Card {
    heard: Vec<i16>,
    gaps: usize,
    late: usize,
    empty: usize,
    elapsed: Duration,
}

struct Capture {
    made: Vec<i16>,
    send: Sender<(Instant, Block)>,
    taken: std::sync::mpsc::Receiver<()>,
    device: JoinHandle<Card>,
    queued: usize,
    limit: usize,
    sent: usize,
}

fn late(delivered: Option<Instant>, due: Instant) -> bool {
    delivered.is_none_or(|at| at > due)
}

fn different(made: &[i16], heard: &[u8]) -> usize {
    let pairs = heard.chunks_exact(4);
    made.chunks_exact(2).len().abs_diff(pairs.len())
        + made
            .chunks_exact(2)
            .zip(pairs)
            .filter(|(a, b)| a[0].to_le_bytes() != b[..2] || a[1].to_le_bytes() != b[2..])
            .count()
}

impl Capture {
    fn new(seconds: usize) -> Result<Self, String> {
        let now = Instant::now();
        if !late(None, now)
            || !late(Some(now + PERIOD), now)
            || late(Some(now), now)
            || different(&[0, 1], &[0, 0, 0, 0]) != 1
            || different(&[0, 1], &[0, 0, 1, 0]) != 0
        {
            return Err("the gap or sample check missed a planted fault".into());
        }
        let limit = seconds * 1000 / FRAME_MS as usize;
        let (send, next) = channel::<(Instant, Block)>();
        let (took, taken) = channel();
        let device = thread::spawn(move || {
            priority();
            let mut card = Card {
                heard: Vec::with_capacity(limit * SAMPLES),
                gaps: 0,
                late: 0,
                empty: 0,
                elapsed: Duration::ZERO,
            };
            let mut prime = VecDeque::new();
            for _ in 0..BLOCKS {
                let Ok(item) = next.recv() else { return card };
                prime.push_back(item);
            }
            let start = Instant::now();
            let mut gap = false;
            for i in 1..=limit {
                let due = start + PERIOD * i as u32;
                thread::sleep(due.saturating_duration_since(Instant::now()));
                let entry = match prime.pop_front().map(Ok).unwrap_or_else(|| next.try_recv()) {
                    Ok(block) => Some(block),
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                };
                let missed = late(entry.as_ref().map(|v| v.0), due);
                card.gaps += usize::from(missed && !gap);
                card.late += usize::from(missed);
                gap = missed;
                if let Some((_, block)) = entry {
                    card.heard.extend_from_slice(&block);
                    if took.send(()).is_err() {
                        break;
                    }
                } else {
                    card.empty += 1;
                    card.heard.extend_from_slice(&[0; SAMPLES]);
                }
            }
            card.elapsed = start.elapsed();
            card
        });
        Ok(Self {
            made: Vec::with_capacity(limit * SAMPLES),
            send,
            taken,
            device,
            queued: 0,
            sent: 0,
            limit,
        })
    }

    fn ready(&mut self) -> bool {
        self.queued -= self.taken.try_iter().count();
        self.sent < self.limit && self.queued < BLOCKS
    }

    fn finish(self, out: &Path) -> Result<(), String> {
        drop(self.send);
        let card = self.device.join().map_err(|_| "file device panicked")?;
        let bytes = (card.heard.len() * 2) as u32;
        let mut wav = Vec::with_capacity(44 + bytes as usize);
        wav.extend(b"RIFF");
        wav.extend((bytes + 36).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend((SOUND_RATE as u32).to_le_bytes());
        wav.extend((SOUND_RATE as u32 * 4).to_le_bytes());
        wav.extend(4u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend(bytes.to_le_bytes());
        wav.extend(card.heard.iter().flat_map(|v| v.to_le_bytes()));
        let path = out.join("device.wav");
        game::write(&path, &wav)?;
        drop(wav);
        let file = game::read(&path)?;
        let different = different(&self.made, file.get(44..).ok_or("missing WAV data")?);
        let nonzero = self.made.chunks_exact(2).filter(|p| p != &[0, 0]).count();
        println!(
            "device {:.3} s, {} stereo pairs, {nonzero} nonzero, {different} different, {} gaps, {} late periods, {} empty periods",
            card.elapsed.as_secs_f64(),
            card.heard.len() / 2,
            card.gaps,
            card.late,
            card.empty
        );
        if card.gaps != 0 || different != 0 || file.len() != 44 + self.limit * BYTES as usize || self.sent != self.limit {
            return Err("incomplete, late or unequal sound".into());
        }
        Ok(())
    }
}

enum Device {
    Live(Speaker),
    File(Capture),
}

pub struct Sound {
    device: Device,
    pending: VecDeque<i16>,
    phase: f64,
}

impl Sound {
    pub fn open(seconds: Option<usize>, measure: bool, mute: bool) -> Result<Self, String> {
        let device = match seconds {
            Some(n) if !measure => Device::File(Capture::new(n)?),
            _ => Device::Live(Speaker::open(seconds.filter(|_| measure), mute)?),
        };
        Ok(Self {
            device,
            pending: VecDeque::with_capacity(SAMPLES * 2),
            phase: 0.0,
        })
    }

    pub fn ended(&self) -> bool {
        matches!(&self.device, Device::File(c) if c.device.is_finished() || c.sent == c.limit)
    }

    pub fn written(&self) -> usize {
        match &self.device {
            Device::Live(s) => s.written.saturating_sub(BLOCKS + 1),
            Device::File(c) => c.sent.saturating_sub(BLOCKS),
        }
    }

    pub fn measured(&self) -> bool {
        matches!(&self.device, Device::Live(s) if s.meter.as_ref().is_some_and(|m|
            s.written >= 2 * BLOCKS + m.seconds * 1000 / FRAME_MS as usize && m.start.elapsed().as_secs() >= m.seconds as u64))
    }

    pub fn wants_frame(&mut self) -> Result<bool, String> {
        loop {
            let ready = match &mut self.device {
                Device::Live(s) => s.ready(),
                Device::File(c) => c.ready(),
            };
            if !ready {
                return Ok(false);
            }
            if self.pending.len() < SAMPLES {
                return Ok(true);
            }
            let mut block = [0; SAMPLES];
            for (v, value) in block.iter_mut().zip(self.pending.drain(..SAMPLES)) {
                *v = value;
            }
            match &mut self.device {
                Device::Live(s) => s.play(block)?,
                Device::File(c) => {
                    c.send.send((Instant::now(), block)).map_err(|_| "device stopped")?;
                    c.queued += 1;
                    c.sent += 1;
                }
            }
        }
    }

    pub fn add(&mut self, samples: &[i16], speed: f32) {
        if let Device::Live(s) = &mut self.device {
            if s.meter.is_some() {
                s.made.extend(samples);
            }
        }
        if let Device::File(c) = &mut self.device {
            let left = c.limit * SAMPLES - c.made.len();
            c.made.extend_from_slice(&samples[..left.min(samples.len())]);
        }
        let fitted = (samples.len() as f32 * speed - SAMPLES as f32).abs() < SAMPLES as f32 / 4.0;
        if speed == 1.0 || fitted {
            self.pending.extend(samples);
        } else {
            for pair in samples.chunks_exact(2) {
                while self.phase < 1.0 {
                    self.pending.extend(pair);
                    self.phase += speed as f64;
                }
                self.phase -= 1.0;
            }
        }
    }

    pub fn finish(self, out: &Path) -> Result<(), String> {
        match self.device {
            Device::File(c) => c.finish(out)?,
            Device::Live(s) => {
                if let Some(m) = &s.meter {
                    m.report(s.written)?;
                }
            }
        }
        Ok(())
    }
}
