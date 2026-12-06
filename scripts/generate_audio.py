#!/usr/bin/env python3
"""Procedural audio for NUTCRACKER: SNOW SIEGE.

Every sound is synthesised here from scratch (no samples, no third-party
recordings). Melodic material paraphrases themes from Tchaikovsky's
"The Nutcracker" (1892, public domain) arranged in a 1930s cartoon-band style:
plucky "orchestra-bell" leads, oom-pah bass, brushed snare.

Output: mono 16-bit WAV, 22050 Hz, into assets/audio/.
Usage:  python scripts/generate_audio.py [out_dir]
"""
import os
import sys
import wave

import numpy as np

SR = 22050
RNG = np.random.default_rng(1892)

# ------------------------------------------------------------------ helpers

NOTE = {"C": 0, "C#": 1, "Db": 1, "D": 2, "D#": 3, "Eb": 3, "E": 4, "F": 5, "F#": 6, "Gb": 6,
        "G": 7, "G#": 8, "Ab": 8, "A": 9, "A#": 10, "Bb": 10, "B": 11}


def freq(name):
    """'A4' -> 440.0; 'R' -> 0 (rest)."""
    if name == "R":
        return 0.0
    n, o = name[:-1], int(name[-1])
    midi = 12 * (o + 1) + NOTE[n]
    return 440.0 * 2 ** ((midi - 69) / 12)


def t_arr(dur):
    return np.arange(int(SR * dur)) / SR


def env_adsr(n, a=0.005, d=0.08, s=0.6, r=0.08):
    e = np.ones(n) * s
    ai, di, ri = int(a * SR), int(d * SR), int(r * SR)
    ai = max(1, min(ai, n))
    e[:ai] = np.linspace(0, 1, ai)
    di = min(di, n - ai)
    if di > 0:
        e[ai:ai + di] = np.linspace(1, s, di)
    ri = min(ri, n)
    if ri > 0:
        e[n - ri:] *= np.linspace(1, 0, ri)
    return e


def osc(kind, f, dur, phase=0.0):
    t = t_arr(dur)
    ph = 2 * np.pi * f * t + phase
    if kind == "sine":
        return np.sin(ph)
    if kind == "tri":
        return 2 / np.pi * np.arcsin(np.sin(ph))
    if kind == "square":
        return np.tanh(np.sin(ph) * 4) * 0.7
    if kind == "saw":
        return 2 * ((f * t) % 1.0) - 1
    raise ValueError(kind)


def noise(dur):
    return RNG.uniform(-1, 1, int(SR * dur))


def lowpass(x, cutoff):
    """One-pole low-pass, cutoff in Hz (scalar or array)."""
    cutoff = np.broadcast_to(np.asarray(cutoff, dtype=float), x.shape)
    a = 1 - np.exp(-2 * np.pi * cutoff / SR)
    y = np.empty_like(x)
    acc = 0.0
    for i in range(len(x)):
        acc += a[i] * (x[i] - acc)
        y[i] = acc
    return y


def lowpass_fast(x, cutoff):
    a = 1 - np.exp(-2 * np.pi * cutoff / SR)
    from itertools import accumulate
    out = np.fromiter(accumulate(x, lambda acc, v: acc + a * (v - acc), initial=0.0), float, len(x) + 1)
    return out[1:]


def highpass(x, cutoff):
    return x - lowpass_fast(x, cutoff)


def sweep(f0, f1, dur, kind="sine", curve=1.0):
    n = int(SR * dur)
    k = np.linspace(0, 1, n) ** curve
    f = f0 + (f1 - f0) * k
    ph = 2 * np.pi * np.cumsum(f) / SR
    if kind == "sine":
        return np.sin(ph)
    if kind == "square":
        return np.tanh(np.sin(ph) * 3) * 0.7
    if kind == "tri":
        return 2 / np.pi * np.arcsin(np.sin(ph))
    return np.sin(ph)


def mix_at(buf, x, start):
    i = int(start * SR)
    if i >= len(buf):
        return
    j = min(len(buf), i + len(x))
    buf[i:j] += x[: j - i]


def add(*xs):
    """Sum signals of different lengths (zero-padded)."""
    n = max(len(x) for x in xs)
    out = np.zeros(n)
    for x in xs:
        out[: len(x)] += x
    return out


def normalize(x, peak=0.89):
    m = np.max(np.abs(x)) + 1e-9
    return x / m * peak


def save(path, x, peak=0.89):
    x = normalize(x, peak)
    pcm = (np.clip(x, -1, 1) * 32767).astype("<i2")
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(pcm.tobytes())


def vinyl(x, amount=0.012):
    """Old-record crackle: sparse clicks plus faint hiss."""
    n = len(x)
    hiss = lowpass_fast(RNG.normal(0, 1, n), 3000) * amount * 0.5
    clicks = np.zeros(n)
    idx = RNG.integers(0, n, n // 2500)
    clicks[idx] = RNG.uniform(-1, 1, len(idx)) * amount * 6
    return x + hiss + clicks


# ------------------------------------------------------------------ instruments

def bell(f, dur, vel=1.0):
    """Celesta / glockenspiel-like: inharmonic partials with fast decay."""
    t = t_arr(dur)
    x = (np.sin(2 * np.pi * f * t) + 0.45 * np.sin(2 * np.pi * f * 2.0 * t) * np.exp(-t * 9)
         + 0.25 * np.sin(2 * np.pi * f * 3.01 * t) * np.exp(-t * 14) + 0.12 * np.sin(2 * np.pi * f * 4.2 * t) * np.exp(-t * 20))
    return x * np.exp(-t * 3.2) * env_adsr(len(t), 0.002, 0.01, 1.0, 0.02) * vel


def pluck(f, dur, vel=1.0, bright=0.5):
    """Pizzicato string / banjo-ish (Karplus-Strong)."""
    n = int(SR * dur)
    period = max(2, int(SR / max(f, 30)))
    buf = RNG.uniform(-1, 1, period)
    out = np.empty(n)
    k = 0.5 + bright * 0.49
    for i in range(n):
        v = buf[i % period]
        nxt = buf[(i + 1) % period]
        buf[i % period] = (v * k + nxt * (1 - k)) * 0.996
        out[i] = v
    return out * vel * env_adsr(n, 0.001, 0.02, 1.0, 0.03)


def reed(f, dur, vel=1.0):
    """Clarinet-ish (odd harmonics) with vibrato."""
    t = t_arr(dur)
    vib = 1 + 0.004 * np.sin(2 * np.pi * 5.5 * t) * np.clip(t * 3, 0, 1)
    ph = 2 * np.pi * f * np.cumsum(vib) / SR
    x = np.sin(ph) + 0.33 * np.sin(3 * ph) + 0.18 * np.sin(5 * ph) + 0.08 * np.sin(7 * ph)
    return x * env_adsr(len(t), 0.03, 0.1, 0.8, 0.06) * vel


def brass(f, dur, vel=1.0):
    t = t_arr(dur)
    vib = 1 + 0.005 * np.sin(2 * np.pi * 6 * t) * np.clip(t * 2, 0, 1)
    ph = 2 * np.pi * f * np.cumsum(vib) / SR
    x = sum(np.sin(k * ph) / k ** 0.9 for k in range(1, 9))
    x = lowpass_fast(x, 1800 + 1200 * vel)
    return x * env_adsr(len(t), 0.025, 0.12, 0.75, 0.07) * vel * 0.6


def tuba(f, dur, vel=1.0):
    t = t_arr(dur)
    ph = 2 * np.pi * f * t
    x = np.sin(ph) + 0.5 * np.sin(2 * ph) + 0.25 * np.sin(3 * ph)
    return x * env_adsr(len(t), 0.01, 0.12, 0.5, 0.05) * vel


def kick(vel=1.0):
    x = sweep(140, 45, 0.22, "sine", 0.4)
    return x * np.exp(-t_arr(0.22) * 16) * vel


def snare(vel=1.0, brush=False):
    d = 0.18 if not brush else 0.12
    n = highpass(noise(d), 1200) * np.exp(-t_arr(d) * (22 if not brush else 30))
    tone = np.sin(2 * np.pi * 190 * t_arr(d)) * np.exp(-t_arr(d) * 30) * 0.4
    return (n + tone) * vel * (0.7 if brush else 1.0)


def hat(vel=1.0):
    d = 0.06
    return highpass(noise(d), 5000) * np.exp(-t_arr(d) * 60) * vel * 0.5


def woodblock(f=900, vel=1.0):
    d = 0.08
    t = t_arr(d)
    return (np.sin(2 * np.pi * f * t) + 0.3 * np.sin(2 * np.pi * f * 2.7 * t)) * np.exp(-t * 55) * vel


# ------------------------------------------------------------------ sequencer

def render_track(length, bpm, parts, swing=0.0):
    """parts: list of (instrument_fn, notes, gain) where notes are
    (beat, name, beats, vel)."""
    beat = 60.0 / bpm
    buf = np.zeros(int(SR * length) + SR)
    for fn, notes, gain in parts:
        for (b, name, nb, vel) in notes:
            if name == "R":
                continue
            s = b * beat
            if swing and (b * 2) % 2 == 1:
                s += swing * beat * 0.5
            dur = max(0.05, nb * beat)
            if fn in (kick, snare, hat, woodblock):
                x = fn(vel) if fn is not woodblock else woodblock(900 if name == "hi" else 650, vel)
            else:
                x = fn(freq(name), dur + 0.05, vel)
            mix_at(buf, x * gain, s)
    return buf[: int(SR * length)]


def seq(pattern, start=0.0, vel=0.9):
    """pattern: list of (name, beats) in order -> note tuples."""
    out = []
    b = start
    for name, nb in pattern:
        out.append((b, name, nb * 0.92, vel))
        b += nb
    return out, b


def repeat(notes, times, length):
    out = []
    for k in range(times):
        out += [(b + k * length, n, d, v) for (b, n, d, v) in notes]
    return out


def make_loop(x, xfade=0.25):
    """Cross-fade tail into head for seamless looping."""
    n = int(SR * xfade)
    head = x[:n].copy()
    tail = x[-n:]
    k = np.linspace(0, 1, n)
    x[:n] = head * k + tail * (1 - k)
    return x[: len(x) - n]


# ------------------------------------------------------------------ music

def music_menu():
    """'March' paraphrase (Nutcracker, Act I), music-box + pizzicato."""
    bpm = 116
    m1 = [("G4", .5), ("G4", .25), ("G4", .25), ("G4", .5), ("D5", .5), ("D5", .5), ("C5", .25), ("B4", .25), ("A4", .5), ("R", .5),
          ("A4", .5), ("A4", .25), ("A4", .25), ("A4", .5), ("E5", .5), ("E5", .5), ("D5", .25), ("C5", .25), ("B4", .5), ("R", .5),
          ("B4", .5), ("C5", .25), ("D5", .25), ("E5", .5), ("D5", .5), ("C5", .5), ("B4", .5), ("A4", .5), ("G4", .5),
          ("F#4", .5), ("G4", .5), ("A4", .5), ("D4", .5), ("G4", 1.5), ("R", .5)]
    mel, L = seq(m1)
    mel2 = [(b + L, n, d, v * 0.9) for (b, n, d, v) in mel]
    bass_pat = [("G2", 1), ("D3", 1), ("G2", 1), ("D3", 1), ("A2", 1), ("E3", 1), ("D3", 1), ("D3", 1),
                ("C3", 1), ("G2", 1), ("D3", 1), ("D3", 1), ("D3", 1), ("D3", 1), ("G2", 1), ("G2", 1)]
    bass, _ = seq(bass_pat, vel=0.8)
    total = L * 2
    bass = repeat(bass, int(np.ceil(total / 16)), 16)
    perc = []
    for b in range(int(total)):
        perc.append((b, "hi" if b % 2 else "lo", 0.1, 0.5))
    snr = [(b + 0.5, "s", .1, 0.25) for b in range(int(total))]
    length = total * 60 / bpm
    x = render_track(length + 0.25, bpm, [
        (bell, mel + mel2, 0.55),
        (pluck, [(b, n, d, v) for (b, n, d, v) in mel + mel2 if n != "R"], 0.25),
        (tuba, bass, 0.45),
        (woodblock, perc, 0.18),
        (snare, snr, 0.12),
    ])
    x = lowpass_fast(x, 7000)
    return vinyl(make_loop(x))


def music_battle():
    """Up-tempo march variation with brass stabs and snare rolls."""
    bpm = 138
    lead = [("D5", .5), ("D5", .25), ("D5", .25), ("D5", .5), ("A5", .5), ("A5", .5), ("G5", .25), ("F#5", .25), ("E5", 1),
            ("E5", .5), ("E5", .25), ("E5", .25), ("E5", .5), ("B5", .5), ("B5", .5), ("A5", .25), ("G5", .25), ("F#5", 1),
            ("F#5", .5), ("G5", .25), ("A5", .25), ("B5", .5), ("A5", .5), ("G5", .5), ("F#5", .5), ("E5", .5), ("D5", .5),
            ("C#5", .5), ("D5", .5), ("E5", .5), ("A4", .5), ("D5", 1.5), ("R", .5)]
    mel, L = seq(lead)
    counter = [("A4", 1), ("F#4", 1), ("A4", 1), ("D5", 1), ("B4", 1), ("G4", 1), ("A4", 2),
               ("D5", 1), ("C#5", 1), ("B4", 1), ("A4", 1), ("G4", 1), ("E4", 1), ("F#4", 2)]
    ctr, cl = seq(counter, vel=0.6)
    bass_pat = [("D2", .5), ("A2", .5)] * 4 + [("A1", .5), ("E2", .5)] * 4 + [("G2", .5), ("D3", .5)] * 2 + [("A2", .5), ("E2", .5)] * 2 + [("D2", .5), ("A2", .5)] * 4
    bass, bl = seq(bass_pat, vel=0.85)
    loops = 2
    total = L * loops
    mel_all = repeat(mel, loops, L)
    ctr_all = repeat(ctr, int(np.ceil(total / cl)), cl)
    bass_all = repeat(bass, int(np.ceil(total / bl)), bl)
    kicks = [(b, "k", .1, 0.9) for b in range(int(total))]
    snr = [(b + 0.5, "s", .1, 0.5) for b in range(int(total))] + [(b * 4 + 3 + k * 0.125, "s", .1, 0.3) for b in range(int(total / 4)) for k in range(4)]
    hats = [(b * 0.5, "h", .1, 0.6) for b in range(int(total * 2))]
    stabs = [(b * 8 + 7, n, .4, 0.9) for b in range(int(total / 8)) for n in ("D4", "F#4", "A4")]
    length = total * 60 / bpm
    x = render_track(length + 0.25, bpm, [
        (bell, mel_all, 0.42),
        (reed, mel_all, 0.22),
        (reed, ctr_all, 0.18),
        (tuba, bass_all, 0.5),
        (kick, kicks, 0.5),
        (snare, snr, 0.22),
        (hat, hats, 0.12),
        (brass, stabs, 0.35),
    ])
    return vinyl(make_loop(x))


def music_boss():
    """Sugar-Plum-Fairy paraphrase turned menacing: E minor, low brass, pounding drums."""
    bpm = 120
    motif = [("B4", .5), ("G4", .5), ("B4", .5), ("A#4", .5), ("F#4", .5), ("G4", .5), ("E4", 1),
             ("E4", .5), ("E4", .5), ("D#4", .5), ("E4", .5), ("F#4", .5), ("G4", .5), ("A4", 1),
             ("B4", .5), ("G4", .5), ("B4", .5), ("A#4", .5), ("F#4", .5), ("G4", .5), ("E4", 1),
             ("C5", .5), ("B4", .5), ("A4", .5), ("G4", .5), ("F#4", .5), ("D#4", .5), ("E4", 1)]
    mel, L = seq(motif)
    up = [(b, n[:-1] + str(int(n[-1]) + 1), d, v) for (b, n, d, v) in mel]
    bass_pat = [("E2", .5), ("E2", .5), ("B1", .5), ("E2", .5)] * 2 + [("C2", .5), ("C2", .5), ("G1", .5), ("C2", .5)] + [("B1", .5), ("B1", .5), ("F#1", .5), ("B1", .5)]
    bass, bl = seq(bass_pat, vel=0.9)
    loops = 2
    total = L * loops
    mel_all = mel + [(b + L, n, d, v) for (b, n, d, v) in up]
    bass_all = repeat(bass, int(np.ceil(total / bl)), bl)
    kicks = [(b * 0.5, "k", .1, 0.9 if b % 2 == 0 else 0.5) for b in range(int(total * 2))]
    snr = [(b + 1, "s", .1, 0.7) for b in range(0, int(total), 2)]
    hats = [(b * 0.25, "h", .1, 0.4) for b in range(int(total * 4))]
    brass_hits = [(b * 4, n, 1.5, 0.95) for b in range(int(total / 4)) for n in ("E3", "G3", "B3")]
    length = total * 60 / bpm
    x = render_track(length + 0.25, bpm, [
        (bell, mel_all, 0.5),
        (reed, [(b, n[:-1] + str(int(n[-1]) - 1), d, v) for (b, n, d, v) in mel_all], 0.22),
        (tuba, bass_all, 0.55),
        (brass, brass_hits, 0.3),
        (kick, kicks, 0.55),
        (snare, snr, 0.3),
        (hat, hats, 0.1),
    ])
    return vinyl(make_loop(x))


def music_victory():
    """'Waltz of the Flowers'-style fanfare and waltz, then a final chord."""
    bpm = 150
    lead = [("D5", 1), ("F#5", 1), ("A5", 1), ("D6", 2), ("A5", 1), ("B5", 1), ("A5", 1), ("F#5", 1), ("G5", 2), ("E5", 1),
            ("C#5", 1), ("E5", 1), ("A5", 1), ("G5", 2), ("F#5", 1), ("E5", 1), ("D5", 1), ("E5", 1), ("D5", 3)]
    mel, L = seq(lead)
    bass = []
    chords = [("D3", "F#4", "A4"), ("D3", "F#4", "A4"), ("G2", "G4", "B4"), ("G2", "G4", "B4"), ("A2", "G4", "C#5"), ("A2", "G4", "C#5"), ("D3", "F#4", "A4"), ("D3", "F#4", "A4")]
    for i, (b, c1, c2) in enumerate(chords):
        s = i * 3
        bass.append((s, b, 1, 0.9))
        for k in (1, 2):
            bass.append((s + k, c1, 0.8, 0.45))
            bass.append((s + k, c2, 0.8, 0.45))
    final = [(L, n, 4, 1.0) for n in ("D4", "F#4", "A4", "D5")]
    length = (L + 5) * 60 / bpm
    x = render_track(length, bpm, [
        (brass, mel + final, 0.5),
        (bell, mel, 0.4),
        (pluck, bass, 0.4),
        (snare, [(L - 1 + k * 0.125, "s", .1, 0.4 + k * 0.05) for k in range(8)], 0.3),
        (kick, [(L, "k", .1, 1.0)], 0.6),
    ])
    return vinyl(x)


def music_defeat():
    """Slow, broken music-box winding down."""
    bpm = 70
    lead = [("E5", 1), ("B4", 1), ("G4", 1), ("E4", 1), ("F#4", 1), ("D#4", 1), ("B3", 2), ("C4", 1), ("A3", 1), ("B3", 1), ("E3", 3)]
    mel, L = seq(lead)
    # music-box slowing down: stretch beats progressively
    slowed = [(b * (1 + b * 0.03), n, d * (1 + b * 0.03), v * (1 - b / (L * 1.6))) for (b, n, d, v) in mel]
    length = (L * 1.6 + 2) * 60 / bpm
    x = render_track(length, bpm, [(bell, slowed, 0.6), (reed, [(b, n[:-1] + str(int(n[-1]) - 1), d, v * 0.5) for (b, n, d, v) in slowed], 0.25)])
    return vinyl(x, 0.02)


# ------------------------------------------------------------------ sfx

def sfx_click():
    return add(woodblock(1200, 1.0), 0.3 * bell(2400, 0.08))


def sfx_shoot():
    t = t_arr(0.16)
    whoosh = lowpass_fast(noise(0.16), 1600) * np.exp(-t * 18)
    thump = sweep(420, 160, 0.16, "sine") * np.exp(-t * 25)
    return whoosh * 0.7 + thump * 0.5


def sfx_hit():
    t = t_arr(0.18)
    crunch = lowpass_fast(noise(0.18), 2500) * np.exp(-t * 28)
    boing = sweep(600, 220, 0.18, "tri") * np.exp(-t * 18)
    return crunch + 0.5 * boing


def sfx_crunch():
    t = t_arr(0.22)
    grains = np.zeros(len(t))
    for _ in range(14):
        mix_at(grains, highpass(noise(0.015), 1500) * RNG.uniform(0.3, 1), RNG.uniform(0, 0.18))
    return grains * np.exp(-t * 6) + lowpass_fast(noise(0.22), 600) * np.exp(-t * 20) * 0.5


def sfx_step():
    t = t_arr(0.09)
    return lowpass_fast(noise(0.09), 1200) * np.exp(-t * 40) + highpass(noise(0.09), 3000) * np.exp(-t * 70) * 0.3


def sfx_jump():
    t = t_arr(0.24)
    return sweep(260, 760, 0.24, "square", 0.7) * np.exp(-t * 6) * 0.6 + lowpass_fast(noise(0.24), 1500) * np.exp(-t * 25) * 0.3


def sfx_land():
    t = t_arr(0.2)
    return add(lowpass_fast(noise(0.2), 900) * np.exp(-t * 20), kick(0.6) * 0.6)


def sfx_slash():
    t = t_arr(0.22)
    sw = highpass(noise(0.22), 2000) * np.sin(np.pi * np.clip(t / 0.18, 0, 1)) ** 2
    ring = bell(1800, 0.22) * 0.25
    return add(sw, ring)


def sfx_collect():
    x = np.zeros(int(SR * 0.35))
    for i, f in enumerate([880, 1175, 1568]):
        mix_at(x, bell(f, 0.2, 0.7), i * 0.06)
    return add(x, sfx_crunch() * 0.3)


def sfx_build():
    t = t_arr(0.45)
    pats = np.zeros(len(t))
    for k in range(3):
        mix_at(pats, lowpass_fast(noise(0.08), 900) * np.exp(-t_arr(0.08) * 40), k * 0.09)
    pop = bell(660, 0.3) * 0.5
    x = pats
    mix_at(x, pop, 0.27)
    mix_at(x, bell(990, 0.2) * 0.35, 0.32)
    return x


def sfx_break():
    t = t_arr(0.6)
    rumble = lowpass_fast(noise(0.6), 700) * np.exp(-t * 6)
    debris = np.zeros(len(t))
    for _ in range(25):
        mix_at(debris, highpass(noise(0.02), 1200) * RNG.uniform(0.2, 0.8), RNG.uniform(0, 0.5))
    return add(rumble + debris * 0.6, kick(1.0) * 0.6)


def sfx_slide():
    t = t_arr(0.45)
    sh = highpass(noise(0.45), 2500) * np.sin(np.pi * t / 0.45) * 0.6
    whistle = sweep(1400, 900, 0.45, "sine") * np.sin(np.pi * t / 0.45) * 0.2
    return sh + whistle


def sfx_roll():
    t = t_arr(0.6)
    rumble = lowpass_fast(noise(0.6), 300) * (0.6 + 0.4 * np.sin(2 * np.pi * 9 * t))
    return rumble * np.sin(np.pi * t / 0.6)


def sfx_freeze():
    x = np.zeros(int(SR * 0.6))
    for k in range(8):
        mix_at(x, bell(1600 + k * 260 + RNG.uniform(-40, 40), 0.3, 0.5), k * 0.035)
    t = t_arr(0.6)
    return x + highpass(noise(0.6), 4000) * np.exp(-t * 6) * 0.25


def sfx_hurt():
    t = t_arr(0.35)
    honk = sweep(520, 230, 0.35, "square") * np.exp(-t * 5)
    return lowpass_fast(honk, 2200) + lowpass_fast(noise(0.35), 800) * np.exp(-t * 25) * 0.5


def sfx_squeak():
    t = t_arr(0.22)
    f = 1800 + 600 * np.sin(np.pi * t / 0.22)
    ph = 2 * np.pi * np.cumsum(f) / SR
    return np.sin(ph) * np.sin(np.pi * t / 0.22) * 0.7


def sfx_laugh():
    """Cartoon villain 'heh-heh-heh': pitched vowel bursts."""
    x = np.zeros(int(SR * 1.1))
    for k in range(5):
        d = 0.13
        t = t_arr(d)
        f0 = 210 - k * 12
        ph = 2 * np.pi * f0 * t
        voice = sum(np.sin(h * ph) * np.exp(-((h * f0 - 700) / 500) ** 2) for h in range(1, 14))
        voice += highpass(noise(d), 2000) * 0.15
        mix_at(x, voice * np.sin(np.pi * t / d) ** 0.7, k * 0.19)
    return x


def sfx_fire():
    t = t_arr(0.5)
    whoosh = lowpass_fast(noise(0.5), 1100) * (1 - np.exp(-t * 30)) * np.exp(-t * 4)
    crackle = np.zeros(len(t))
    for _ in range(20):
        mix_at(crackle, highpass(noise(0.006), 2000), RNG.uniform(0, 0.45))
    return whoosh + crackle * 0.4


def sfx_cannon():
    t = t_arr(0.7)
    boom = sweep(110, 35, 0.7, "sine", 0.5) * np.exp(-t * 5)
    blast = lowpass_fast(noise(0.7), 1400) * np.exp(-t * 9)
    return boom + blast * 0.8


def sfx_melt():
    t = t_arr(0.7)
    hiss = highpass(noise(0.7), 3000) * np.exp(-t * 3) * 0.4
    x = hiss
    for k in range(5):
        mix_at(x, sweep(500, 1500, 0.06, "sine") * 0.4, 0.1 + k * 0.11)
    return x


def sfx_wind():
    d = 6.0
    t = t_arr(d)
    n = noise(d)
    lfo = 0.55 + 0.45 * np.sin(2 * np.pi * t / d * 2) * np.sin(2 * np.pi * t / d * 3 + 1)
    x = lowpass_fast(n, 900) * lfo
    whistle = np.sin(2 * np.pi * np.cumsum(700 + 180 * np.sin(2 * np.pi * t / d * 3)) / SR) * 0.05 * lfo
    return make_loop(x + whistle, 0.5)


def sfx_ult_charge():
    t = t_arr(1.0)
    rise = sweep(200, 1600, 1.0, "tri", 1.6) * np.clip(t * 3, 0, 1)
    shimmer = np.zeros(len(t))
    for k in range(12):
        mix_at(shimmer, bell(1000 + k * 150, 0.2, 0.4), k * 0.075)
    return rise * 0.5 + shimmer + highpass(noise(1.0), 3000) * t * 0.3


def sfx_ult_boom():
    t = t_arr(1.4)
    boom = sweep(90, 30, 1.4, "sine", 0.4) * np.exp(-t * 3)
    blast = lowpass_fast(noise(1.4), 2000) * np.exp(-t * 4)
    sparkle = np.zeros(len(t))
    for k in range(16):
        mix_at(sparkle, bell(RNG.uniform(1500, 3500), 0.4, 0.3), 0.1 + RNG.uniform(0, 0.9))
    return boom + blast * 0.7 + sparkle


def sfx_fanfare():
    x = np.zeros(int(SR * 1.3))
    for i, n in enumerate(["G4", "C5", "E5", "G5"]):
        mix_at(x, brass(freq(n), 0.3 if i < 3 else 0.9, 0.9), i * 0.13)
    for n in ["C5", "E5", "G5"]:
        mix_at(x, brass(freq(n), 0.8, 0.6), 0.39)
    return x


def sfx_roar():
    d = 1.4
    t = t_arr(d)
    f0 = 85 + 35 * np.sin(np.pi * t / d)
    ph = 2 * np.pi * np.cumsum(f0) / SR
    growl = np.tanh(3 * (np.sin(ph) + 0.6 * np.sin(2 * ph) + 0.4 * np.sin(3.1 * ph))) * (1 + 0.4 * np.sin(2 * np.pi * 28 * t))
    breath = lowpass_fast(noise(d), 1200) * 0.6
    env = np.clip(t * 6, 0, 1) * np.exp(-np.maximum(t - 0.8, 0) * 5)
    return lowpass_fast(growl + breath, 2200) * env


SFX = {
    "click": sfx_click, "shoot": sfx_shoot, "hit": sfx_hit, "crunch": sfx_crunch, "step": sfx_step,
    "jump": sfx_jump, "land": sfx_land, "slash": sfx_slash, "collect": sfx_collect, "build": sfx_build,
    "break": sfx_break, "slide": sfx_slide, "roll": sfx_roll, "freeze": sfx_freeze, "hurt": sfx_hurt,
    "squeak": sfx_squeak, "laugh": sfx_laugh, "fire": sfx_fire, "cannon": sfx_cannon, "melt": sfx_melt,
    "wind": sfx_wind, "ult_charge": sfx_ult_charge, "ult_boom": sfx_ult_boom, "fanfare": sfx_fanfare,
    "roar": sfx_roar,
}
MUSIC = {
    "music_menu": music_menu, "music_battle": music_battle, "music_boss": music_boss,
    "music_victory": music_victory, "music_defeat": music_defeat,
}


def main():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    out = sys.argv[1] if len(sys.argv) > 1 else os.path.join(root, "assets", "audio")
    os.makedirs(out, exist_ok=True)
    total = 0
    for name, fn in list(SFX.items()) + list(MUSIC.items()):
        x = fn()
        p = os.path.join(out, name + ".wav")
        save(p, x, 0.8 if name.startswith("music") else 0.89)
        sz = os.path.getsize(p)
        total += sz
        print(f"{name:14s} {len(x) / SR:6.2f}s {sz / 1024:8.1f} KiB")
    print(f"total {total / 1e6:.2f} MB")


if __name__ == "__main__":
    main()
