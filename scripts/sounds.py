# Synthesizes kennel's two notification sounds, a warm marimba, into
# desktop/assets/sounds: done.wav, E5, G#5 then B5 rising, for a finished
# turn, and needs-you.wav, B5 then E6, for a tab that needs you. The app
# carries both inside its binary (platform/*/alert.rs). Plain Python 3, no
# packages, and byte-identical on every run on the same machine:
#
#     python3 -I scripts/sounds.py

import math
import os
import struct
import wave

# 24 kHz mono 16-bit. Every partial but E6's highest is under 12 kHz, and
# that one is 34 dB down and gone in 20 ms, so it is left out, not aliased.
RATE = 24000
# Cut where the last note has decayed 60 dB below the peak, with a short
# fade so the cut doesn't click.
FLOOR = 0.001
FADE = 0.02

E5, GS5, B5, E6 = 659.25, 830.61, 987.77, 1318.5


def marimba(freq, length):
    partials = [(k, a) for k, a in ((1, 1.0), (3.9, 0.25), (9.2, 0.04)) if freq * k < RATE / 2]
    out = []
    for i in range(int(RATE * length)):
        t = i / RATE
        attack = min(1.0, t / 0.004)
        out.append(attack * sum(
            a * math.sin(2 * math.pi * freq * k * t) * math.exp(-t * 7.0 * (1 + 0.6 * k))
            for k, a in partials
        ))
    return out


def mix(*notes):
    out = [0.0] * max(int(RATE * start) + len(note) for start, note in notes)
    for start, note in notes:
        offset = int(RATE * start)
        for i, s in enumerate(note):
            out[offset + i] += s
    return out


def write(path, samples):
    peak = max(abs(s) for s in samples)
    end = max(i for i, s in enumerate(samples) if abs(s) >= peak * FLOOR) + 1
    fade = int(RATE * FADE)
    samples = samples[:end]
    for i in range(min(fade, end)):
        samples[end - 1 - i] *= i / fade
    # Half of full scale, so it never sounds harsh.
    gain = 0.5 / peak
    frames = b"".join(struct.pack("<h", round(s * gain * 32767)) for s in samples)
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(frames)
    print(f"{os.path.basename(path)}: {len(samples) / RATE:.2f} s, {os.path.getsize(path)} bytes")


out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "desktop", "assets", "sounds")
os.makedirs(out, exist_ok=True)
write(os.path.join(out, "done.wav"), mix((0, marimba(E5, 0.6)), (0.09, marimba(GS5, 0.6)), (0.18, marimba(B5, 0.9))))
write(os.path.join(out, "needs-you.wav"), mix((0, marimba(B5, 0.45)), (0.20, marimba(E6, 0.8))))
