import argparse
import os
import hashlib
import struct
import subprocess
import sys
import time
import wave
import zlib
from pathlib import Path

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import numpy as np

RATE = 44100
SIX = bytes(i >> 2 for i in range(256))
LOGO = 'plain'
LOGO_SIZES = ['224x224', '224x186', '224x163', '224x93']
QUIET = f'''[dosbox]
logo={LOGO}
show recorded filename=false
quit warning=false
captures=capture
[log]
logfile=dosbox.log
'''


def refused_logo():
    def piece(tag, data):
        return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data))

    return b'\x89PNG\r\n\x1a\n' + piece(b'IHDR', struct.pack('>IIBBBBB', 1, 1, 8, 2, 0, 0, 0)) \
        + piece(b'IDAT', zlib.compress(bytes(4))) + piece(b'IEND', b'')


def run(work, program, limit):
    (work / 'capture').mkdir()
    for size in LOGO_SIZES:
        (work / f'{LOGO}{size}.png').write_bytes(refused_logo())
    text = (work / 'base.conf').read_text() + QUIET
    text += '[cpu]\nturbo=true\nstop turbo on key=false\n'
    text += '[autoexec]\n@echo off\nimgmount c HardDiskDrive.img\nc:\nDX-CAPTURE /V /A /-D T1GO.COM\nexit\n'
    (work / 'run.conf').write_text(text, newline='\n')
    env = dict(os.environ, SDL_VIDEODRIVER='dummy', SDL_AUDIODRIVER='dummy')
    began = time.time()
    p = subprocess.Popen([program, '-conf', 'run.conf', '-nomenu', '-nogui', '-noconsole', '-nopromptfolder'],
                         cwd=work, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                         creationflags=subprocess.CREATE_NO_WINDOW)
    marks = []
    try:
        while p.poll() is None and time.time() - began < limit:
            time.sleep(0.25)
            grown = sum(f.stat().st_size for f in (work / 'capture').glob('*.wav'))
            marks.append((time.time() - began, grown))
    finally:
        killed = p.poll() is None
        if killed:
            p.kill()
        p.wait()
    (work / 'wall.txt').write_text(''.join(f'{t:.2f} {b}\n' for t, b in marks), newline='\n')
    if killed or p.returncode:
        raise SystemExit(f'DOSBox-X timeout={killed}, status={p.returncode}')
    print(f'DOSBox-X fast {time.time()-began:.2f}s wall')


def chunks(data, at, end):
    while at + 8 <= end:
        tag, size = data[at:at + 4], struct.unpack_from('<I', data, at + 4)[0]
        if tag in (b'RIFF', b'LIST'):
            kind = data[at + 8:at + 12]
            if kind in (b'AVI ', b'AVIX', b'movi', b'rec ', b'hdrl', b'strl'):
                yield from chunks(data, at + 12, min(end, at + 8 + size) if size else end)
        else:
            yield tag, at + 8, size
        at += 8 + size + (size & 1)


def avi(path):
    data = path.read_bytes()
    frames, sound, total, size, rate, silent = [], [], 0, None, None, False
    for tag, at, length in chunks(data, 0, len(data)):
        if tag == b'strh' and data[at:at + 4] == b'vids':
            scale, per = struct.unpack_from('<II', data, at + 20)
            rate = per / scale
        elif tag == b'strf' and size is None:
            size = struct.unpack_from('<ii', data, at + 4)
        elif tag == b'00dc':
            frames.append(total)
            silent = True
        elif tag == b'01wb':
            sound.append(data[at:at + length])
            total += length // 4
            if silent:
                frames[-1] = total
                silent = False
    return size, rate, frames, b''.join(sound)


def pictures(path, size):
    p = subprocess.Popen(['ffmpeg', '-v', 'error', '-i', str(path), '-map', '0:v', '-fps_mode', 'passthrough', '-f', 'rawvideo',
                          '-pix_fmt', 'rgb24', '-'], stdout=subprocess.PIPE, stdin=subprocess.DEVNULL, bufsize=1 << 24,
                         creationflags=subprocess.CREATE_NO_WINDOW)
    length = size[0] * size[1] * 3
    while True:
        raw = p.stdout.read(length)
        if len(raw) < length:
            break
        yield raw
    if p.wait():
        raise SystemExit('ffmpeg failed')


def convert(work, width, height):
    waves = sorted((work / 'capture').glob('*.wav'))
    if len(waves) != 1:
        raise SystemExit(f'{len(waves)} sound files recorded, one expected')
    with wave.open(str(waves[0]), 'rb') as w:
        if (w.getframerate(), w.getnchannels(), w.getsampwidth()) != (RATE, 2, 2):
            raise SystemExit('the sound is not 44100 Hz, stereo, 16 bit')
        whole = w.readframes(w.getnframes())
    sound = np.frombuffer(whole, dtype=np.int16).reshape(-1, 2)
    level = np.abs(sound[:, 0].astype(np.int32) - int(sound[0, 0]))
    zero = int(np.nonzero(level > 200)[0][0])
    (work / 'ordinary.pcm').write_bytes(sound[zero:].tobytes())
    print(f'sound {len(sound) / RATE:.2f}s recorded, sync at sample {zero}')
    before, last = 0, None
    changes = []
    for path in sorted((work / 'capture').glob('*.avi'), key=lambda p: p.stat().st_mtime_ns):
        size, rate, frames, track = avi(path)
        part = np.frombuffer(track, dtype=np.int16).reshape(-1, 2)
        at = place(sound, part, before)
        before = at + len(part) if at is not None else before
        said = 'silent, placed in order' if at is None else f'starts at sample {at}'
        print(f'{path.name}: {size[0]} x {size[1]}, {rate:.3f} pictures a second, {len(frames)} pictures, {said}')
        if size[0] not in (width, 2 * width) or size[1] not in (height, 2 * height):
            continue
        if at is None:
            raise SystemExit('cannot locate AVI in sound')
        count = 0
        for raw in pictures(path, size):
            if count >= len(frames):
                raise SystemExit('extra AVI frame')
            sample = at + frames[count] - zero
            count += 1
            if sample < 0:
                continue
            if size != (width, height):
                dots = np.frombuffer(raw, dtype=np.uint8).reshape(size[1], size[0], 3)
                raw = dots[::size[1] // height, ::size[0] // width].tobytes()
            if raw != last:
                last = raw
                now = hashlib.sha256(raw.translate(SIX)).hexdigest()
                if not changes or now != changes[-1][1]:
                    changes.append((sample, now))
        if count != len(frames):
            raise SystemExit(f'only {count} of {len(frames)} frames decoded')
    (work / 'ordinary.pictures').write_text(''.join(f'{t} {h}\n' for t, h in changes), newline='\n')


def place(sound, part, before):
    if len(part) == 0:
        return before
    want = part.tobytes()
    whole = sound.tobytes()
    at = whole.find(want, before * 4)
    while at >= 0 and at % 4:
        at = whole.find(want, at + 1)
    return None if at < 0 else at // 4


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    ap.add_argument('work', type=Path)
    ap.add_argument('program')
    ap.add_argument('width', type=int)
    ap.add_argument('height', type=int)
    ap.add_argument('--limit', type=int, default=1200)
    a = ap.parse_args()
    run(a.work, a.program, a.limit)
    convert(a.work, a.width, a.height)
