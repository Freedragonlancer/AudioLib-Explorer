"""Shape a local carrier WAV with a mono or stereo gesture. Output is a new float WAV."""
import argparse
import math
from pathlib import Path

import numpy as np
import soundfile as sf
from scipy.signal import butter, sosfiltfilt


def read_source(path):
    if path.suffix.lower() not in {".wav", ".bwf"}:
        raise ValueError("Expected a WAV/BWF file")
    audio, rate = sf.read(path, dtype="float64", always_2d=True)
    if not len(audio) or audio.shape[1] not in (1, 2) or not np.isfinite(audio).all():
        raise ValueError(f"Invalid mono/stereo input: {path}")
    if not np.any(audio):
        raise ValueError(f"Silent input: {path}")
    return audio, rate


def envelope(x, rate, attack, release):
    # Linked power across channels avoids cancelling an out-of-phase stereo gesture.
    power = np.mean(x * x, axis=1)
    rise, fall = (-math.expm1(-1000.0 / (rate * ms)) for ms in (attack, release))
    result = np.empty_like(power)
    state = 0.0
    for i, value in enumerate(power):
        state += (value - state) * (rise if value > state else fall)
        result[i] = state
    return np.sqrt(np.maximum(result, 0.0))


def bands(x, rate, splits):
    # Differences of cumulative low passes plus a residual reconstruct the input.
    previous = 0.0
    for hz in splits:
        low = sosfiltfilt(butter(2, hz, fs=rate, output="sos"), x, axis=0)
        yield low - previous
        previous = low
    yield x - previous


def transfer(gesture, carrier, rate, splits, attack, release, depth):
    if len(gesture) != len(carrier):
        raise ValueError("Match frame counts and sync anchors first")
    if not 0 <= depth <= 1 or not all(math.isfinite(v) and v > 0 for v in (attack, release)):
        raise ValueError("Depth must be 0..1 and times must be positive and finite")
    if any(not 0 < hz < rate / 2 for hz in splits) or any(
            a >= b for a, b in zip(splits, splits[1:])):
        raise ValueError("Splits must rise strictly between zero and Nyquist")
    if splits and len(carrier) <= 9:
        raise ValueError("Multiband filtering needs more than 9 frames")
    if depth == 0:
        return carrier.copy()
    controls = [envelope(b, rate, attack, release) for b in bands(gesture, rate, splits)]
    scale = max(float(np.max(c)) for c in controls)
    if not math.isfinite(scale) or scale <= 0:
        raise ValueError("No usable gesture envelope")
    result = (1.0 - depth) * carrier
    for b, env in zip(bands(carrier, rate, splits), controls):
        result += depth * b * (env / scale)[:, None]
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("gesture", "carrier", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--splits", nargs="+", type=float, default=[], metavar="HZ")
    parser.add_argument("--attack-ms", type=float, default=5.0)
    parser.add_argument("--release-ms", type=float, default=45.0)
    parser.add_argument("--depth", type=float, default=1.0)
    args = parser.parse_args()
    if args.output.suffix.lower() != ".wav" or args.output.exists() or args.output.is_symlink():
        parser.error("Choose a new .wav output")
    gesture, sr = read_source(args.gesture)
    carrier, rate = read_source(args.carrier)
    if rate != sr:
        parser.error("Match sample rates first")
    out = transfer(gesture, carrier, rate, args.splits, args.attack_ms,
                   args.release_ms, args.depth)
    peak = float(np.max(np.abs(out)))
    if not np.isfinite(out).all() or not 0 < peak <= np.finfo(np.float32).max:
        parser.error("Silent or invalid result. Check source overlap and levels")
    with sf.SoundFile(args.output, "x", rate, out.shape[1], format="WAV", subtype="FLOAT") as f:
        f.write(out)
    print(f"{args.output}: {len(out)} frames, {rate} Hz, sample peak {20*math.log10(peak):.2f} dBFS")
    if peak >= 1:
        print("Review gain before playback. No normalization or limiting applied.")


if __name__ == "__main__":
    main()
