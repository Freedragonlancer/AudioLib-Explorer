"""Pack aligned WAV layers into an editable REAPER project."""
import argparse
import json
import math
from pathlib import Path
from tempfile import TemporaryDirectory
from uuid import uuid4

import numpy as np
import soundfile as sf


def check(ok, message):
    if not ok:
        raise ValueError(message)


def unique_keys(pairs):
    result = {}
    for key, value in pairs:
        check(key not in result, f"Duplicate key {key}")
        result[key] = value
    return result


def label(value):
    check(isinstance(value, str) and value.strip() and value.isprintable()
          and not any(c in value for c in '"\\'), f"Unsafe label {value!r}")
    return value


def guid():
    return "{" + str(uuid4()).upper() + "}"


def item(name, filename, start, length):
    return [
        "<ITEM", f"POSITION {start:.12f}", f"LENGTH {length:.12f}", "LOOP 0",
        "FADEIN 0 0 0 1 0 0 0", "FADEOUT 0 0 0 1 0 0 0",
        "IGUID " + guid(), f'NAME "{name}"', "VOLPAN 1 0 1 -1", "SOFFS 0",
        "PLAYRATE 1 1 0 -1 0 0.0025", "CHANMODE 0", "GUID " + guid(),
        "<SOURCE WAVE", f'FILE "{filename}"', ">", ">",
    ]


def db(value):
    return round(20 * math.log10(value), 3) if value > 0 else None


def build(manifest, out):
    cfg = json.loads(manifest.read_text(encoding="utf-8-sig"), object_pairs_hook=unique_keys)
    groups, events = cfg["groups"], cfg["events"]
    check(isinstance(groups, dict) and groups, "Choose at least one fader")
    check(isinstance(events, list) and events, "No events")
    tracks, roles = {}, set()
    for name, tags in groups.items():
        label(name)
        check(isinstance(tags, list) and tags and
              all(isinstance(tag, str) and tag.strip() for tag in tags), f"Check roles for {name}")
        roles.update(tags)
        tracks[name] = [
            "<TRACK " + guid(), f'NAME "{name}"', "VOLPAN 1 0 -1 -1 1",
            "MUTESOLO 0 0 0", "NCHAN 2", "MAINSEND 1 0", "ISBUS 0 0",
        ]
    # Keep the main-signal guard for layouts that opt into it.
    expects_main = "main" in roles
    gap = float(cfg.get("gap_ms", 350))
    check(math.isfinite(gap) and gap >= 0, "Invalid gap_ms")
    (out / "Layers").mkdir()
    cursor, rate, channels = 0, None, None
    markers, report, names, used = [], [], set(), set()
    for i, event in enumerate(events, 1):
        name, clips = label(event["name"]), event["tracks"]
        check(name not in names, f"Duplicate event {name}")
        names.add(name)
        check(isinstance(clips, dict) and clips and clips.keys() <= groups.keys(),
              f"Unknown or empty tracks in {name}")
        if expects_main:
            check(any("main" in groups[t] for t in clips), f"Missing main group in {name}")
        frames, reference, printed, sources, peaks = None, None, None, set(), {}
        tagged, main_sum, role_counts = None, None, {}
        for j, track in enumerate(tracks, 1):
            if track not in clips:
                continue
            paths = clips[track]
            check(isinstance(paths, list) and paths, f"No sources for {name} / {track}")
            mixed = None
            for entry in paths:
                if tagged is None:
                    tagged = isinstance(entry, dict)
                check(isinstance(entry, dict) == tagged,
                      f"Use either tagged sources or legacy paths throughout {name}")
                role = None
                if tagged:
                    rel, role = entry.get("path"), entry.get("role")
                    check(isinstance(role, str) and role in groups[track],
                          f"Missing or incompatible source role in {name} / {track}")
                    role_counts[role] = role_counts.get(role, 0) + 1
                else:
                    rel = entry
                check(isinstance(rel, str) and not Path(rel).anchor and ":" not in rel,
                      "Expected a local relative WAV path")
                path = (manifest.parent / rel).resolve(strict=True)
                check(path.is_relative_to(manifest.parent) and path.suffix.lower() in (".wav", ".bwf"),
                      f"Source outside local WAV folder: {rel}")
                check(path not in sources, f"Source counted twice in {name}: {rel}")
                sources.add(path)
                x, sr = sf.read(path, dtype="float64", always_2d=True)
                check(len(x) and np.isfinite(x).all() and x.shape[1] in (1, 2), f"Invalid audio: {rel}")
                if rate is None:
                    rate, channels = sr, x.shape[1]
                if frames is None:
                    frames = len(x)
                    reference, printed = np.zeros_like(x), np.zeros_like(x)
                check((sr, len(x), x.shape[1]) == (rate, frames, channels),
                      f"Align sample rate, channels and event length before packing: {rel}")
                reference += x
                if role == "main":
                    if main_sum is None:
                        main_sum = np.zeros_like(x)
                    main_sum += x
                if mixed is None:
                    mixed = np.zeros_like(x)
                mixed += x
            used.add(track)
            filename = f"Layers/{i:03d}_{j:02d}.wav"
            sf.write(out / filename, mixed, rate, subtype="FLOAT", format="WAV")
            y, sr = sf.read(out / filename, always_2d=True)
            check(sr == rate and y.shape == mixed.shape and np.isfinite(y).all(), "Write failed")
            printed += y
            peaks[track] = db(float(np.max(np.abs(y))))
            tracks[track].extend(item(name, filename, cursor / rate, frames / rate))
        if expects_main and tagged:
            check(main_sum is not None and np.any(main_sum),
                  f"Missing or silent main sources in {name}")
        elif expects_main:
            print(f"Warning: {name} uses legacy paths. Main source presence unverified.")
        start, end = cursor / rate, (cursor + frames) / rate
        markers.extend([f'MARKER {i} {start:.12f} "{name}" 1 0 1 R {guid()} 0 1',
                        f'MARKER {i} {end:.12f} "" 1'])
        peak = float(np.max(np.abs(printed)))
        error = float(np.max(np.abs(printed - reference)))
        check(error <= 1e-6 * max(1.0, peak), f"Unexpected summing difference in {name}")
        check(peak > 0, f"Silent sum in {name}")
        if peak >= 1 or any(p is not None and p >= 0 for p in peaks.values()):
            print(f"Warning: review headroom in {name}. No gain or limiting applied.")
        report.append(dict(name=name, start_frame=cursor, frames=frames, peak_dbfs=db(peak),
                           track_peak_dbfs=peaks, sum_error_peak=error,
                           source_role_counts=role_counts if tagged else None,
                           main_source_check="nonzero_tagged_sum" if main_sum is not None else "unverified"))
        cursor += frames + round(gap * rate / 1000)
    check(used == groups.keys(), "Remove globally empty tracks or reassign their roles")
    rpp = ['<REAPER_PROJECT 0.1 "7.86/x64" 0', f"SAMPLERATE {rate} 1 0", "PANLAW 1",
           "TIMELOCKMODE 0", "ITEMMIX 1", "CURSOR 0", f"RENDER_FMT {rate} {channels} 0",
           "MASTER_VOLUME 1 0 -1 -1 1", *markers]
    for track in tracks.values():
        rpp.extend(track + [">"])
    (out / "Premix.rpp").write_text("\n".join(rpp + [">", ""]), encoding="utf-8")
    info = dict(stage="pre_premix", sample_rate=rate, channels=channels, groups=groups, events=report)
    (out / "Layout.json").write_text(json.dumps(info, ensure_ascii=False, indent=2), encoding="utf-8")


def pack(manifest, destination):
    manifest = Path(manifest).resolve(strict=True)
    target = Path(destination).absolute()
    check(not target.exists() and not target.is_symlink(), "Choose a new output directory")
    target.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=target.parent) as tmp:
        stage = Path(tmp) / "project"
        stage.mkdir()
        build(manifest, stage)
        check(not target.exists(), "Destination appeared during packaging")
        stage.rename(target)
    return target / "Premix.rpp"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    print(pack(args.manifest, args.destination))
