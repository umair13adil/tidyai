#!/usr/bin/env python3
"""Makes the music that Memories offers, in src/assets/music.

The tunes are written here for TidyAI, so there is no other owner to ask. They are
played with the MuseScore_General SoundFont (MIT, with public domain and CC0 parts).
Needs fluidsynth and ffmpeg. On Debian or Ubuntu:

    apt install fluidsynth ffmpeg musescore-general-soundfont
    python3 scripts/music.py [name ...]
"""

import random
import re
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

SOUNDFONT = "/usr/share/sounds/sf3/MuseScore_General_Full.sf3"
OUT = Path(__file__).parent.parent / "src" / "assets" / "music"
TICKS = 480
DRUMS = 9
KICK, STICK, SNARE, CLAP, HAT, TAMBOURINE, CRASH, SHAKER = 36, 37, 38, 39, 42, 54, 49, 70

STEPS = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}


def pitch(name: str) -> int:
    """ "C4" is 60, "F#3" is 54."""
    step = STEPS[name[0]] + name.count("#") - name.count("b")
    return 12 * (int(name[-1]) + 1) + step


class Song:
    def __init__(self, bpm: float, bar: int = 4):
        self.bpm, self.bar = bpm, bar
        self.events: list[tuple[int, int, bytes]] = []
        self.channels = 0
        # The same small irregularities every time, so a new run gives the same file.
        self.rng = random.Random(7)

    def part(self, program: int, volume: int, pan: int = 64, reverb: int = 50) -> int:
        channel = self.channels if self.channels < DRUMS else self.channels + 1
        self.channels += 1
        return self.setup(channel, program, volume, pan, reverb)

    def drums(self, volume: int, kit: int = 0) -> int:
        return self.setup(DRUMS, kit, volume, 64, 30)

    def setup(self, ch: int, program: int, volume: int, pan: int, reverb: int) -> int:
        self.events.append((0, 0, bytes([0xC0 | ch, program])))
        for control, value in ((7, volume), (10, pan), (91, reverb), (93, 0)):
            self.events.append((0, 0, bytes([0xB0 | ch, control, value])))
        return ch

    def note(self, ch: int, beat: float, length: float, key: int, loud: float):
        """Plays one note. People are never exactly on the beat, so neither is this."""
        start = max(0, round((beat + self.rng.uniform(-0.012, 0.012)) * TICKS))
        end = start + max(20, round(length * TICKS))
        velocity = max(1, min(127, round(loud + self.rng.uniform(-5, 5))))
        self.events.append((start, 2, bytes([0x90 | ch, key, velocity])))
        self.events.append((end, 1, bytes([0x80 | ch, key, 0])))

    def pedal(self, ch: int, beat: float, length: float):
        self.events.append((round((beat + 0.05) * TICKS), 1, bytes([0xB0 | ch, 64, 127])))
        self.events.append((round((beat + length - 0.03) * TICKS), 1, bytes([0xB0 | ch, 64, 0])))

    def swell(self, ch: int, beat: float, length: float, low: int, high: int):
        """Gets louder or softer over time."""
        for i in range(17):
            at = round((beat + length * i / 16) * TICKS)
            self.events.append((at, 1, bytes([0xB0 | ch, 11, round(low + (high - low) * i / 16)])))

    def chord(self, ch: int, beat: float, length: float, names: str, loud: float, spread: float = 0.0):
        for i, name in enumerate(names.split()):
            self.note(ch, beat + i * spread, length - i * spread, pitch(name), loud)

    def tune(self, ch: int, bar: int, text: str, loud: float, up: int = 0):
        """ "E5:1.5 D5:.5 -:2 | ..." is notes with their length in beats, one bar after the other."""
        for i, measure in enumerate(text.split("|")):
            beat = float((bar + i) * self.bar)
            for item in measure.split():
                name, length = item.split(":")
                if name != "-":
                    # The first beat of a bar carries a little more weight.
                    weight = 5 if beat % self.bar == 0 else 0
                    self.note(ch, beat, float(length) * 0.97, pitch(name) + up, loud + weight)
                beat += float(length)
            if abs(beat - (bar + i + 1) * self.bar) > 1e-6:
                raise ValueError(f"Bar {bar + i} has the wrong length: {measure}")

    def midi(self) -> bytes:
        track = b"\x00\xff\x51\x03" + round(60e6 / self.bpm).to_bytes(3, "big")
        now = 0
        for at, _, data in sorted(self.events, key=lambda e: (e[0], e[1])):
            track += varlen(at - now) + data
            now = at
        track += b"\x00\xff\x2f\x00"
        return b"MThd" + struct.pack(">IHHH", 6, 0, 1, TICKS) + b"MTrk" + struct.pack(">I", len(track)) + track


def varlen(n: int) -> bytes:
    out = [n & 0x7F]
    while n := n >> 7:
        out.append(n & 0x7F | 0x80)
    return bytes(reversed(out))


# ------------------------------------------------------------------- tunes ---


def golden_days() -> Song:
    """Slow piano, with strings that come in later."""
    s = Song(74)
    piano, strings, cello = s.part(0, 104, 60, 70), s.part(48, 62, 74, 80), s.part(42, 66, 50, 70)
    # Bass note, then the notes the left hand walks through.
    chords = [
        "C3 G3 C4 E4", "B2 G3 B3 D4", "A2 E3 A3 C4", "F2 C3 F3 A3",
        "C3 G3 C4 E4", "E3 G3 C4 E4", "F2 C3 F3 A3", "G2 D3 G3 B3",
        "A2 E3 A3 C4", "F2 C3 F3 A3", "C3 G3 C4 E4", "G2 D3 G3 B3",
        "F2 C3 F3 A3", "G2 D3 F3 B3",
    ]
    for i, names in enumerate(chords):
        notes = [pitch(n) for n in names.split()]
        walk = [notes[k] for k in (0, 1, 2, 3, 2, 3, 2, 1)]
        s.pedal(piano, i * 4, 4)
        for k, key in enumerate(walk):
            s.note(piano, i * 4 + k / 2, 0.6, key, 50 if k else 58)
        if i >= 4:
            s.chord(strings, i * 4, 4, " ".join(names.split()[1:]), 62)
            s.note(cello, i * 4, 3.95, notes[0], 66)
    s.tune(
        piano, 0,
        "-:1 E5:1 G5:1 E5:1 | D5:2 -:1 B4:1 | C5:1.5 D5:.5 E5:1 A4:1 | C5:3 -:1 |"
        "-:1 E5:1 G5:1 C6:1 | B5:1 G5:2 E5:1 | A5:1.5 G5:.5 F5:1 E5:1 | D5:3 -:1 |"
        "C6:1.5 B5:.5 A5:1 E5:1 | F5:1 A5:2 G5:1 | G5:1.5 E5:.5 C5:1 E5:1 | D5:2 G5:2 |"
        "A5:1.5 G5:.5 F5:1 C5:1 | D5:2 B4:1 D5:1",
        76,
    )
    s.swell(strings, 16, 16, 60, 110)
    s.swell(strings, 32, 24, 110, 90)
    s.pedal(piano, 56, 6)
    s.chord(piano, 56, 6, "C3 G3 C4 E4 G4 C5", 58, 0.09)
    s.chord(strings, 56, 5, "G3 C4 E4", 54)
    return s


def open_road() -> Song:
    """Fingerpicked guitar with a light beat."""
    s = Song(106)
    guitar, second, bass = s.part(25, 100, 48, 40), s.part(24, 84, 84, 50), s.part(32, 88, 64, 20)
    bells, drums = s.part(9, 62, 76, 70), s.drums(66)
    shapes = {
        "G": "G2 D3 G3 B3 G4", "D": "F#2 D3 A3 D4 F#4", "Em": "E2 E3 G3 B3 G4",
        "C": "C3 G3 C4 E4 G4", "Am": "A2 E3 A3 C4 E4", "D4": "D3 A3 D4 F#4 A4",
    }
    bars = "G D Em C G D C C G D Em C Am C G D C D4 Em C".split()
    for i, name in enumerate(bars):
        n = [pitch(x) for x in shapes[name].split()]
        for k, key in enumerate((n[0], n[3], n[1], n[4], n[2], n[3], n[1], n[4])):
            s.note(guitar, i * 4 + k / 2, 0.9, key, 76 if k in (0, 4) else 62)
        if i >= 4:
            low = n[0] - 12 if n[0] >= 40 else n[0]
            s.note(bass, i * 4, 1.4, low, 78)
            s.note(bass, i * 4 + 1.5, 0.5, low, 62)
            s.note(bass, i * 4 + 2, 1.8, low + (0 if name == "D" else 7), 70)
            for k in range(8):
                s.note(drums, i * 4 + k / 2, 0.2, SHAKER, 66 if k % 2 else 42)
        if i >= 8:
            s.note(drums, i * 4, 0.3, KICK, 74)
            s.note(drums, i * 4 + 2.5, 0.3, KICK, 58)
            s.note(drums, i * 4 + 1, 0.3, STICK, 52)
            s.note(drums, i * 4 + 3, 0.3, STICK, 56)
    song = (
        "B4:1 D5:1 G5:1.5 F#5:.5 | A5:1 F#5:1 D5:2 | G5:1 F#5:1 E5:1 B4:1 | C5:1 E5:2 -:1 |"
        "B4:1 D5:1 G5:1.5 A5:.5 | B5:1 A5:1 F#5:2 | G5:1.5 E5:.5 C5:1 E5:1 | D5:3 -:1 |"
    )
    s.tune(second, 4, song + "C5:1 E5:1 A5:1.5 G5:.5 | E5:1 G5:2 E5:1 | D5:1.5 G5:.5 B5:2 | A5:2 F#5:2", 80)
    s.tune(second, 16, "G5:1.5 E5:.5 G5:2 | F#5:1.5 D5:.5 A5:2 | B5:1.5 A5:.5 G5:1 E5:1 | G5:2 E5:1 D5:1", 84)
    s.tune(bells, 12, "E6:2 -:2 | G5:2 -:2 | B5:2 -:2 | A5:2 -:2 | G5:1 E6:1 -:2 | F#5:1 D6:1 -:2 | G5:1 B5:1 -:2 | E6:1 G6:1 -:2", 58)
    s.chord(guitar, 80, 5, "G2 D3 G3 B3 D4 G4", 72, 0.05)
    s.note(bass, 80, 4, pitch("G1"), 74)
    s.note(second, 80, 4, pitch("G5"), 72)
    return s


def sunday_waltz() -> Song:
    """An old-time waltz, at home with the film strip."""
    s = Song(126, 3)
    accordion, piano, bass = s.part(21, 70, 52, 55), s.part(0, 78, 78, 45), s.part(32, 84, 64, 25)
    clarinet = s.part(71, 66, 40, 60)
    shapes = {
        "F": ("F2", "A3 C4 F4"), "C7": ("C2", "G3 Bb3 E4"), "Dm": ("D2", "A3 D4 F4"),
        "Gm": ("G2", "G3 Bb3 D4"), "Bb": ("Bb1", "Bb3 D4 F4"), "A7": ("A1", "G3 C#4 E4"),
        "Fc": ("C2", "A3 C4 F4"),
    }
    bars = "F F C7 C7 C7 C7 F F F F Dm Dm Gm C7 F F Bb Bb F F A7 A7 Dm Dm Bb Bb Fc C7 F F".split()
    for i, name in enumerate(bars):
        low, high = shapes[name]
        root = pitch(low)
        # The bass moves to the fifth in every second bar of the same chord.
        again = i > 0 and bars[i - 1] == name and i % 2 == 1
        s.note(bass, i * 3, 1.3, root + (7 if again and root < 38 else -5 if again else 0), 80)
        s.chord(piano, i * 3 + 1, 0.45, high, 56)
        s.chord(piano, i * 3 + 2, 0.45, high, 50)
    first = "C5:2 A4:1 | F5:2 E5:1 | E5:1 D5:1 G4:1 | Bb4:3 | Bb4:2 G4:1 | E5:2 D5:1 | D5:1 C5:1 A4:1 | C5:3 |"
    s.tune(accordion, 0, first + "C5:2 A4:1 | F5:2 G5:1 | A5:2 F5:1 | D5:3 | G5:1 F5:1 D5:1 | C5:1 E5:1 G5:1 | F5:3 | -:3", 80)
    s.tune(clarinet, 16, "D5:2 F5:1 | Bb5:3 | A5:2 F5:1 | C5:3 | C#5:2 E5:1 | G5:2 E5:1 | F5:1 E5:1 D5:1 | A4:3", 78)
    s.tune(accordion, 24, "D5:2 F5:1 | Bb5:1 A5:1 G5:1 | A5:2 F5:1 | G5:1 E5:1 C5:1 | F5:3 | F5:2 -:1", 84)
    s.tune(clarinet, 24, "Bb4:3 | D5:3 | C5:3 | Bb4:3 | A4:3 | A4:2 -:1", 64)
    s.note(bass, 90, 2.5, pitch("F1"), 82)
    s.chord(piano, 90, 2.5, "F3 A3 C4 F4", 66, 0.03)
    s.chord(accordion, 90, 2, "A4 C5 F5", 66)
    return s


def good_times() -> Song:
    """Happy strumming, claps and a whistle."""
    s = Song(118)
    strum, piano, bass = s.part(24, 92, 44, 35), s.part(0, 74, 82, 45), s.part(33, 92, 64, 15)
    whistle, bells, drums = s.part(78, 66, 60, 60), s.part(9, 64, 78, 60), s.drums(84)
    shapes = {
        "D": ("D2", "A3 D4 F#4 A4"), "A": ("A1", "A3 C#4 E4 A4"), "Bm": ("B1", "B3 D4 F#4 B4"),
        "G": ("G1", "B3 D4 G4 B4"), "Em": ("E2", "B3 E4 G4 B4"),
    }
    bars = "D A Bm G D A G G D A Bm G D A G A G A Bm G Em A".split()
    # Down, down up, up down up: (beat, loudness, upwards)
    rhythm = ((0, 78, False), (1, 70, False), (1.5, 54, True), (2.5, 62, True), (3, 70, False), (3.5, 54, True))
    for i, name in enumerate(bars):
        low, high = shapes[name]
        root, notes = pitch(low), high.split()
        for beat, loud, up in rhythm:
            s.chord(strum, i * 4 + beat, 0.42, " ".join(reversed(notes) if up else notes), loud, 0.018)
        if i >= 2:
            for k in (1, 3):
                s.note(drums, i * 4 + k, 0.2, CLAP, 80)
        if i >= 4:
            for beat, key in ((0, root), (1.5, root), (2, root + 7), (3, root + 7), (3.5, root)):
                s.note(bass, i * 4 + beat, 0.45, key, 82)
            for beat in (0, 2, 2.5):
                s.note(drums, i * 4 + beat, 0.2, KICK, 88 if beat != 2.5 else 66)
            for k in range(8):
                s.note(drums, i * 4 + k / 2, 0.1, TAMBOURINE, 58 if k % 2 else 38)
        if i >= 8:
            s.chord(piano, i * 4, 1.4, " ".join(notes[:3]), 66)
            s.chord(piano, i * 4 + 2.5, 1, " ".join(notes[:3]), 58)
    hook = "F#5:1 A5:.5 A5:.5 B5:1 A5:1 | E5:1 A5:.5 A5:.5 C#6:1 A5:1 | D6:1 C#6:.5 B5:.5 A5:1 F#5:1 |"
    s.tune(whistle, 4, hook + "G5:1.5 B5:.5 A5:2 |" + hook.replace("D6:1 C#6:.5 B5:.5 A5:1 F#5:1", "B5:1 A5:.5 G5:.5 E5:1 G5:1") + "D5:3 -:1", 78)
    s.tune(whistle, 16, "B5:1 G5:1 D6:1.5 B5:.5 | C#6:1 A5:1 E5:2 | D6:1 B5:1 F#5:1.5 A5:.5 | B5:2 G5:2 | G5:1 B5:1 E6:1.5 D6:.5 | C#6:1 B5:1 A5:2", 84)
    s.tune(bells, 12, "F#6:1 D6:1 A5:2 | E6:1 C#6:1 A5:2 | B5:1 D6:1 G6:2 | E6:1 C#6:1 A5:2", 66)
    s.chord(strum, 88, 3, "D3 A3 D4 F#4 A4 D5", 84, 0.03)
    s.chord(piano, 88, 3, "D4 F#4 A4", 72)
    s.note(bass, 88, 3, pitch("D2"), 88)
    s.note(whistle, 88, 2, pitch("D6"), 74)
    s.note(drums, 88, 1, CRASH, 62)
    s.note(drums, 88, 0.3, KICK, 90)
    return s


def late_evening() -> Song:
    """Mellow keys over a lazy beat."""
    s = Song(78)
    keys, bass, vibes = s.part(4, 100, 58, 45), s.part(33, 90, 64, 10), s.part(11, 74, 80, 70)
    drums = s.drums(70)
    shapes = {
        "Fmaj9": ("F1", "A3 C4 E4 G4"), "Em7": ("E1", "G3 B3 D4 E4"), "Dm9": ("D2", "F3 A3 C4 E4"),
        "Cmaj7": ("C2", "E3 G3 B3 D4"), "G13": ("G1", "F3 A3 B3 E4"), "Am9": ("A1", "G3 C4 E4 B4"),
    }
    bars = "Fmaj9 Em7 Dm9 Cmaj7 Fmaj9 Em7 Dm9 G13 Fmaj9 Em7 Am9 Am9 Dm9 G13".split()
    late = 0.1  # The second half of each beat waits a little.
    for i, name in enumerate(bars):
        low, high = shapes[name]
        root = pitch(low)
        s.chord(keys, i * 4, 1.9, high, 66, 0.03)
        s.chord(keys, i * 4 + 2.5 + late, 1.3, high, 54, 0.02)
        if i >= 2:
            s.note(bass, i * 4, 1.6, root, 84)
            s.note(bass, i * 4 + 2.5 + late, 0.9, root + 7, 70)
            s.note(bass, i * 4 + 3.5 + late, 0.35, root + 12 if root < 34 else root, 58)
            s.note(drums, i * 4, 0.3, KICK, 82)
            s.note(drums, i * 4 + 2.5 + late, 0.3, KICK, 68)
            for k in (1, 3):
                s.note(drums, i * 4 + k + 0.02, 0.2, STICK, 66)
            for k in range(8):
                s.note(drums, i * 4 + k / 2 + (late if k % 2 else 0), 0.1, HAT, 34 if k % 2 else 46)
    s.tune(
        vibes, 4,
        "E5:1.5 G5:.5 C6:2 | B5:1.5 G5:.5 E5:2 | E5:1 A5:1 G5:1.5 E5:.5 | D5:3 -:1 |"
        "C6:1.5 B5:.5 A5:1 G5:1 | B5:2 G5:1 E5:1 | A5:1.5 G5:.5 E5:1 C5:1 | E5:3 -:1 |"
        "A5:1 G5:1 E5:1 D5:1 | G5:2 E5:1 D5:1",
        70,
    )
    s.chord(keys, 56, 6, "C3 G3 B3 E4 G4", 62, 0.08)
    s.note(bass, 56, 5, pitch("C2"), 80)
    s.note(vibes, 56, 4, pitch("C5"), 62)
    return s


def big_adventure() -> Song:
    """Strings and horns that keep growing."""
    s = Song(104)
    runs, strings, low = s.part(48, 76, 44, 55), s.part(48, 74, 80, 70), s.part(43, 90, 64, 50)
    piano, horns, timpani = s.part(0, 84, 60, 55), s.part(60, 88, 52, 75), s.part(47, 88, 64, 60)
    drums = s.drums(70, 48)
    shapes = {
        "Dm": ("D2", "D4 F4 A4"), "Bb": ("Bb1", "D4 F4 Bb4"), "F": ("F2", "C4 F4 A4"),
        "C": ("C2", "C4 E4 G4"), "Gm": ("G2", "D4 G4 Bb4"), "A": ("A1", "C#4 E4 A4"),
    }
    bars = "Dm Bb F C Dm Bb F C Dm Bb F C Gm Bb F C Bb C".split()
    for i, name in enumerate(bars):
        root, notes = pitch(shapes[name][0]), [pitch(n) for n in shapes[name][1].split()]
        grow = min(1.0, i / 12)
        for k in range(8):
            key = notes[(0, 1, 2, 1, 0, 1, 2, 1)[k]]
            s.note(piano, i * 4 + k / 2, 0.45, key, 74 + 6 * grow + (8 if k % 4 == 0 else 0))
            if i >= 4:
                s.note(runs, i * 4 + k / 2, 0.3, key, 72 + 16 * grow + (10 if k % 4 == 0 else 0))
        s.note(low, i * 4, 3.9, root, 76 + 16 * grow)
        if i >= 8:
            for n in notes:
                s.note(strings, i * 4, 3.95, n + 12, 62 + 24 * grow)
            s.note(timpani, i * 4, 1, root + (12 if root < 38 else 0), 82 + 14 * grow)
            s.note(timpani, i * 4 + 2.5, 0.5, root + (12 if root < 38 else 0), 64)
            s.note(timpani, i * 4 + 3, 1, root + (12 if root < 38 else 0), 74)
    s.tune(horns, 4, "D4:3 E4:1 | F4:2 D4:2 | C4:3 F4:1 | G4:4", 74)
    s.tune(horns, 8, "A4:3 G4:1 | F4:2 D4:2 | F4:1.5 G4:.5 A4:2 | G4:3 E4:1", 88)
    s.tune(horns, 12, "Bb4:3 G4:1 | F4:2 D4:1 F4:1 | A4:2 C5:2 | G4:3 G4:1 | Bb4:2 D5:2 | C5:2 E5:2", 96)
    for i in (8, 12, 18):
        s.note(drums, i * 4, 2, CRASH, 74)
    s.swell(runs, 16, 32, 80, 120)
    for k, name in enumerate(("F1", "F2", "C3")):
        s.note(low, 72, 5 - k * 0.1, pitch(name), 92)
    s.chord(strings, 72, 5, "A4 C5 F5", 84)
    s.chord(horns, 72, 5, "F4 A4 C5 F5", 90)
    s.chord(piano, 72, 5, "F3 C4 F4 A4", 80, 0.02)
    s.note(timpani, 72, 2, pitch("F2"), 100)
    return s


TUNES = {
    "golden-days": golden_days,
    "open-road": open_road,
    "sunday-waltz": sunday_waltz,
    "good-times": good_times,
    "late-evening": late_evening,
    "big-adventure": big_adventure,
}


def make(name: str):
    with tempfile.TemporaryDirectory() as tmp:
        midi, wav = Path(tmp, "tune.mid"), Path(tmp, "tune.wav")
        midi.write_bytes(TUNES[name]().midi())
        room = ["-o", "synth.reverb.room-size=0.6", "-o", "synth.reverb.level=0.5", "-o", "synth.chorus.active=0"]
        subprocess.run(["fluidsynth", "-ni", "-q", "-g", "0.6", "-r", "48000", *room, "-F", str(wav), SOUNDFONT, str(midi)], check=True)
        # No silence at the start, a soft end, and the same loudness for all tunes.
        trim = "silenceremove=start_periods=1:start_threshold=-60dB"
        end = "areverse,silenceremove=start_periods=1:start_threshold=-50dB,afade=d=1.5,areverse"
        gain = -16 - loudness(wav)
        level = f"volume={gain:.2f}dB,alimiter=limit=0.84:level=0"
        command = ["ffmpeg", "-v", "error", "-y", "-i", str(wav), "-af", f"{trim},{end},{level}", "-ar", "48000"]
        tags = ["-metadata", f"title={name.replace('-', ' ').capitalize()}", "-metadata", "artist=TidyAI", "-fflags", "+bitexact"]
        subprocess.run([*command, "-b:a", "128k", *tags, str(OUT / f"{name}.mp3")], check=True)


def loudness(wav: Path) -> float:
    """How loud people hear it, in LUFS."""
    log = subprocess.run(["ffmpeg", "-i", str(wav), "-af", "ebur128", "-f", "null", "-"], check=True, capture_output=True, text=True).stderr
    return float(re.findall(r"I:\s+(-[\d.]+) LUFS", log)[-1])


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    for tune in sys.argv[1:] or TUNES:
        make(tune)
        print(tune)
