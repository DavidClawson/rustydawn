#!/usr/bin/env python3
"""Makes expansion/SOUNDS/DRONELOW1.WAV, a drone's low battery: two falling
beeps. It's made from nothing but arithmetic, with no recording in it.

    tools/drone_sound.py
"""
import math
import struct
import wave
from pathlib import Path

RATE = 22050
OUT = Path(__file__).resolve().parent.parent / "expansion/SOUNDS/DRONELOW1.WAV"


def beep(hz, seconds, level=0.34):
    n = int(RATE * seconds)
    out = []
    for i in range(n):
        t = i / RATE
        # A small speaker: the tone, and a little of its third harmonic.
        s = math.sin(math.tau * hz * t) + 0.22 * math.sin(math.tau * 3 * hz * t)
        # In and out over 4 and 25 ms, so it doesn't click.
        s *= min(1, t / 0.004, (n - i) / RATE / 0.025)
        out.append(s * level)
    return out


gap = [0.0] * int(RATE * 0.05)
samples = beep(1568, 0.09) + gap + beep(1175, 0.15) + gap
with wave.open(str(OUT), "wb") as w:
    w.setnchannels(1)
    w.setsampwidth(2)
    w.setframerate(RATE)
    w.writeframes(b"".join(struct.pack("<h", round(s * 32767)) for s in samples))
print(OUT, f"{len(samples) / RATE:.2f} s")
