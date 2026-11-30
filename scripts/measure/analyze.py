"""`quickcam.exe --measure`가 남긴 것을 읽어 report.json을 쓰고 판정한다.

ffmpeg와 ffprobe는 CI 러너에 측정 도구로만 깐다. 앱과 배포물은 쓰지 않는다.
사용법: python analyze.py <측정 폴더>
"""

import array
import json
import re
import subprocess
import sys
from pathlib import Path

RATE = 48_000
# 판정 기준
MAX_OFFSET_MS = 80
MAX_SAVE_MB = 2048
# 60초 저장이 20초 저장보다 이만큼 넘게 쓰면 녹화 길이에 비례해 는 것으로 본다.
MAX_GROWTH_MB = 300
MAX_PIXELS = 2
MAX_LENGTH_ERROR_MS = 200
# CPU 인코더가 열지 않는 크기는 저장 창에 이 까닭이 나와야 한다(mp4.rs의 TOO_LARGE).
REFUSED_SIZES = {"7680x2160": "mp4에는 큽니다. 자르거나 GIF로"}


def run(*arguments):
    return subprocess.run(
        arguments, check=True, capture_output=True, stdin=subprocess.DEVNULL, timeout=300
    )


def pcm_from_file(path):
    raw = run(
        "ffmpeg", "-v", "error", "-i", str(path), "-map", "0:a:0",
        # 소리의 첫 시각을 0에 맞춰 영상 시각과 같은 축에 둔다.
        "-af", "aresample=async=1:first_pts=0",
        "-ac", "1", "-ar", str(RATE), "-f", "s16le", "-",
    ).stdout
    return array.array("h", raw)


def onsets(samples, rate):
    """0.3초 넘게 조용하다가 소리가 시작한 자리마다 (시각 ms, 주파수)."""
    peak = max((abs(value) for value in samples), default=0)
    if peak < 500:
        return []
    threshold = peak * 0.25
    quiet = int(rate * 0.3)
    found = []
    last_loud = -quiet - 1
    for index, value in enumerate(samples):
        if abs(value) < threshold:
            continue
        if index - last_loud > quiet:
            piece = samples[index + rate // 100 : index + rate * 7 // 100]
            crossings = sum(1 for a, b in zip(piece, piece[1:]) if (a < 0) != (b < 0))
            frequency = crossings * rate / (2 * len(piece)) if piece else 0
            found.append((index * 1000 / rate, frequency))
        last_loud = index
    return found


def flash_onsets(path):
    """어두운 화면 다음 처음 밝아진 프레임의 시각(ms)."""
    text = run(
        "ffmpeg", "-v", "error", "-i", str(path), "-map", "0:v:0",
        "-vf", "signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-",
        "-f", "null", "-",
    ).stdout.decode()
    found = []
    bright = False
    time = 0.0
    for line in text.splitlines():
        if match := re.search(r"pts_time:([0-9.]+)", line):
            time = float(match.group(1))
        elif match := re.search(r"YAVG=([0-9.]+)", line):
            now = float(match.group(1)) > 128
            if now and not bright:
                found.append(time * 1000)
            bright = now
    return found


def volume(path):
    text = run(
        "ffmpeg", "-hide_banner", "-i", str(path), "-map", "0:a:0",
        "-af", "volumedetect", "-f", "null", "-",
    ).stderr.decode(errors="replace")
    return {
        key: float(match.group(1))
        for key in ("mean_volume", "max_volume")
        if (match := re.search(key + r": (-?[0-9.]+|-inf) dB", text))
    }


def streams(path):
    data = json.loads(
        run(
            "ffprobe", "-v", "error", "-of", "json",
            "-show_entries", "stream=codec_type,codec_name,start_time,duration,width,height",
            str(path),
        ).stdout
    )
    return data["streams"]


def nearest(values, target, limit, key=lambda value: value):
    close = [value for value in values if abs(key(value) - target) <= limit]
    return min(close, key=lambda value: abs(key(value) - target), default=None)


def match_tones(tones, sounds, flashes):
    """소리는 높이로, 번쩍임은 녹화 시계에서 있어야 할 자리로 짝짓는다."""
    rows = []
    for tone in tones:
        sound = nearest(sounds, tone["frequency"], 60, key=lambda value: value[1])
        row = {
            "frequency": tone["frequency"],
            "paused": tone["paused"],
            "expected_ms": round(tone["expected_ms"], 1),
            "sound_ms": None if sound is None else round(sound[0], 1),
        }
        if not tone["paused"]:
            flash = nearest(flashes, tone["expected_ms"], 450)
            row["flash_ms"] = None if flash is None else round(flash, 1)
            if sound is not None and flash is not None:
                row["sound_minus_flash_ms"] = round(sound[0] - flash, 1)
        rows.append(row)
    return rows


def largest(rows):
    values = [abs(row["sound_minus_flash_ms"]) for row in rows if "sound_minus_flash_ms" in row]
    return max(values, default=None)


def judge_sound(folder, measured):
    video = folder / "sound.mp4"
    result = {"measured": measured, "failures": []}
    failures = result["failures"]
    result["streams"] = streams(video)
    kinds = [stream["codec_type"] for stream in result["streams"]]
    flashes = flash_onsets(video)
    result["flash_onsets_ms"] = [round(value, 1) for value in flashes]
    live = [tone for tone in measured["tones"] if not tone["paused"]]
    if len(flashes) != len(live):
        failures.append(f"번쩍임이 {len(flashes)}번입니다. {len(live)}번이어야 합니다")
    if "audio" not in kinds:
        failures.append("mp4에 소리 트랙이 없습니다")
        return result
    result["volume_db"] = volume(video)
    sounds = onsets(pcm_from_file(video), RATE)
    result["sound_onsets"] = [[round(time, 1), round(hz)] for time, hz in sounds]
    if len(sounds) != len(live):
        failures.append(f"시험음이 {len(sounds)}번입니다. {len(live)}번이어야 합니다")
    result["tones"] = match_tones(measured["tones"], sounds, flashes)
    for row in result["tones"]:
        if row["paused"] and row["sound_ms"] is not None:
            failures.append(f"일시정지 중의 {row['frequency']}Hz 소리가 섞였습니다")
        if not row["paused"] and "sound_minus_flash_ms" not in row:
            failures.append(f"{row['frequency']}Hz의 소리나 번쩍임을 찾지 못했습니다")
    lead = measured.get("lead_before_picture_ms", 0)
    if lead > MAX_OFFSET_MS:
        failures.append(f"녹화 시계가 화면보다 {lead}ms 먼저 시작합니다 (기준 {MAX_OFFSET_MS}ms)")
    result["max_offset_ms"] = largest(result["tones"])
    if result["max_offset_ms"] is None or result["max_offset_ms"] > MAX_OFFSET_MS:
        failures.append(f"어긋남 최대 {result['max_offset_ms']}ms (기준 {MAX_OFFSET_MS}ms)")

    # 저장 전 프로젝트(PCM과 프레임 시각)에서 같은 값. 녹화와 인코딩 가운데 어디서 생겼는지 가른다.
    audio = measured["audio"]
    if audio["status"] == "recorded":
        raw = array.array("h", (folder / "sound-project" / audio["file"]).read_bytes())
        mono = raw[:: audio["channels"]]
        before = onsets(mono, audio["sample_rate"])
        rows = match_tones(measured["tones"], before, measured["project_flash_ms"])
        result["project"] = {"tones": rows, "max_offset_ms": largest(rows)}
    return result


def judge_memory(runs):
    result = {"measured": runs, "failures": []}
    failures = result["failures"]
    if any("save_peak" not in value or "error" in value for value in runs.values()):
        failures.append("메모리를 끝까지 재지 못했습니다")
        return result
    short, long = (runs[key]["save_peak"] for key in ("20", "60"))
    for key in ("working_set_mb", "private_mb"):
        result[f"growth_{key}"] = long[key] - short[key]
        if long[key] > MAX_SAVE_MB:
            failures.append(f"60초 저장 최대 {key} {long[key]}MB (기준 {MAX_SAVE_MB}MB)")
        if long[key] - short[key] > MAX_GROWTH_MB:
            failures.append(
                f"저장 최대 {key}가 녹화 길이에 비례해 늡니다: 20초 {short[key]}MB, 60초 {long[key]}MB"
            )
    return result


def judge_encode(folder, size, measured):
    result = {"size": size, "measured": measured, "failures": []}
    failures = result["failures"]
    if size in REFUSED_SIZES:
        if measured.get("error") != REFUSED_SIZES[size]:
            failures.append(f"실패 까닭이 {measured.get('error')!r}입니다")
        return result
    if "error" in measured or "mp4" not in measured:
        failures.append(measured.get("error", "잰 값이 없습니다"))
        return result
    video = folder / f"encode-{size}.mp4"
    result["streams"] = streams(video)
    found = {stream["codec_type"]: stream for stream in result["streams"]}
    expected = [int(side) for side in size.split("x")]
    actual = [found.get("video", {}).get(key) for key in ("width", "height")]
    if actual != expected:
        failures.append(f"영상 크기가 {actual}입니다. {expected}이어야 합니다")
    if "audio" not in found:
        failures.append("mp4에 소리 트랙이 없습니다")
    result["flash_onsets_ms"] = [round(value, 1) for value in flash_onsets(video)]
    if len(result["flash_onsets_ms"]) != measured["flashes"]:
        failures.append(
            f"번쩍임이 {len(result['flash_onsets_ms'])}번입니다. {measured['flashes']}번이어야 합니다"
        )
    length = measured["mp4"]["duration_ms"]
    if abs(length - measured["project_ms"]) > MAX_LENGTH_ERROR_MS:
        failures.append(f"파일 길이 {length}ms (프로젝트 {measured['project_ms']}ms)")
    return result


def judge_display(name, measured):
    failures = []
    if "error" in measured:
        failures.append(measured["error"])
    checks = {}
    try:
        checks["picked"] = measured["picked"]["error_px"]
        for moment in ("ready", "recording"):
            checks[f"{moment}_frame"] = measured[moment]["frame"]["error_px"]
            checks[f"{moment}_bar"] = measured[moment]["bar"]["error_px"]
        first = measured["first_frame"]
        checks["frame_size"] = first["size_error_px"]
        checks["top_left_marker"] = first["top_left_marker"]["error_px"]
        checks["bottom_right_marker"] = first["bottom_right_marker"]["error_px"]
    except KeyError as missing:
        failures.append(f"잰 값이 없습니다: {missing}")
    for key, value in checks.items():
        if value is None or value > MAX_PIXELS:
            failures.append(f"{key} 어긋남 {value}px (기준 {MAX_PIXELS}px)")
    return {"name": name, "errors_px": checks, "failures": failures, "measured": measured}


# 대기 중 막대와 틀 끌기. 따로 적지 않은 조작은 녹화할 곳과 틀이 커서만큼, 막대는 1px 안에서 같이 움직인다.
DRAG_CASES = (
    "padding", "fps", "record-drag", "width-field", "to-top", "to-bottom", "below",
    "window", "frame-move", "frame-down", "frame-side", "record-click", "recording-drag",
)
STILL_CASES = {"width-field", "window", "record-click", "recording-drag"}
RECORDING_CASES = {"record-click", "recording-drag"}
MAX_BAR_DRAG_PIXELS = 1
# 틀을 잡아 화면 밖까지 끄는 조작. 영역은 있던 모니터의 끝에서 멈춘다.
OFF_SCREEN_CASES = {"frame-down", "frame-side"}


def stopped_at_edge(case, monitor):
    x, y, width, height = case["before"]["region"]
    left, top, screen_width, screen_height = monitor
    if case["name"] == "frame-down":
        return [0, top + screen_height - y - height]
    if case["by"][0] > 0:
        return [left + screen_width - x - width, 0]
    return [left - x, 0]


def judge_off_screen(case, monitor, result):
    wanted = stopped_at_edge(case, monitor)
    failures = []
    result["region_before"] = case["before"]["region"]
    for label in ("held", "after"):
        places = case[label]
        if not places:
            continue
        result[f"{label}_region"] = places["region"]
        found = result[label]["region"]
        if found != wanted:
            failures.append(f"{label}: 영역 이동 {found} (기대 {wanted}), 영역 {places['region']}")
        x, y, width, height = places["region"]
        left, top, frame_width, frame_height = places["frame"]
        if not (left <= x and top <= y and left + frame_width >= x + width
                and top + frame_height >= y + height):
            failures.append(f"{label}: 틀 {places['frame']}이 영역을 두르지 않습니다")
    if case["held"] and case["held"]["region"] != case["after"]["region"]:
        failures.append("놓은 뒤 커서를 따라 더 움직였습니다")
    return failures


def moved(before, now):
    return {
        key: [now[key][0] - before[key][0], now[key][1] - before[key][1]]
        for key in ("region", "frame", "bar")
    }


def judge_drag_case(case, work, monitor):
    name, before, after = case["name"], case["before"], case["after"]
    held = case["held"]
    failures = []
    moments = [(label, places) for label, places in (("held", held), ("after", after)) if places]
    result = {"name": name, "by": case["by"], "recording": case["recording"]}
    for label, places in moments:
        result[label] = moved(before, places)
        result[label]["bar_minus_frame"] = [
            result[label]["bar"][i] - result[label]["frame"][i] for i in (0, 1)
        ]
    if name not in ("record-click",) and held is None:
        failures.append("놓기 전 값을 재지 못했습니다")
    if case["recording"] != (name in RECORDING_CASES):
        failures.append(f"녹화 중이 {case['recording']}입니다")
    if name in OFF_SCREEN_CASES:
        failures += judge_off_screen(case, monitor, result)
    elif name == "to-top":
        # 막대 위 끝이 작업 영역 위 끝에서 멈추고 틀 아래로 뒤집히지 않는다.
        for label, places in moments:
            bar, region = places["bar"], places["region"]
            if abs(bar[1] - work[1]) > MAX_BAR_DRAG_PIXELS:
                failures.append(f"{label}: 막대 위 끝 {bar[1]} (작업 영역 {work[1]})")
            if bar[1] + bar[3] > region[1]:
                failures.append(f"{label}: 막대가 틀 위에 있지 않습니다")
            if result[label]["region"] != result[label]["frame"]:
                failures.append(f"{label}: 영역과 틀의 이동량이 다릅니다")
        if held and held["region"] != after["region"]:
            failures.append("놓은 뒤 커서를 따라 더 움직였습니다")
    else:
        wanted = [0, 0] if name in STILL_CASES else case["by"]
        if name == "to-bottom":
            # 영역의 아래 끝이 화면 아래 끝에 닿는 만큼만 움직인다.
            region = before["region"]
            wanted = [0, monitor[1] + monitor[3] - region[1] - region[3]]
            if held and held["region"] != after["region"]:
                failures.append("놓은 뒤 커서를 따라 더 움직였습니다")
        for label, _ in moments:
            found = result[label]
            if found["region"] != wanted or found["frame"] != wanted:
                failures.append(
                    f"{label}: 영역 {found['region']}, 틀 {found['frame']} (기대 {wanted})"
                )
            if any(abs(found["bar"][i] - wanted[i]) > MAX_BAR_DRAG_PIXELS for i in (0, 1)):
                failures.append(f"{label}: 막대 {found['bar']} (기대 {wanted})")
    if name == "below":
        for label, places in moments:
            if places["bar"][1] < places["region"][1] + places["region"][3]:
                failures.append(f"{label}: 막대가 틀 아래에 있지 않습니다")
    if name == "width-field":
        result["selected_px"] = case.get("selected_px")
        if not case.get("selected_px"):
            failures.append("가로 칸의 글이 골라지지 않았습니다")
    result["failures"] = failures
    return result


def judge_drag(name, measured):
    failures = [measured["error"]] if "error" in measured else []
    cases = [
        judge_drag_case(case, measured["work"], measured["monitor"])
        for case in measured.get("cases", [])
    ]
    missing = [wanted for wanted in DRAG_CASES if wanted not in {case["name"] for case in cases}]
    if missing:
        failures.append(f"재지 못한 조작: {missing}")
    failures += [f"{case['name']}: {text}" for case in cases for text in case["failures"]]
    return {"name": name, "scale": measured.get("scale"), "monitor": measured.get("monitor"),
            "cases": cases, "failures": failures}


def load(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def main(folder):
    report = {
        "thresholds": {
            "offset_ms": MAX_OFFSET_MS,
            "save_mb": MAX_SAVE_MB,
            "growth_mb": MAX_GROWTH_MB,
            "pixels": MAX_PIXELS,
        },
        "setup": load(folder / "setup.json") if (folder / "setup.json").exists() else None,
    }
    sound = folder / "sound.json"
    if sound.exists() and (folder / "sound.mp4").exists():
        report["sound"] = judge_sound(folder, load(sound))
    else:
        report["sound"] = {
            "failures": ["소리 측정 결과가 없습니다"],
            "measured": load(sound) if sound.exists() else None,
        }
    report["memory"] = judge_memory(
        {
            seconds: load(path) if (path := folder / f"memory-{seconds}.json").exists() else {}
            for seconds in ("20", "60")
        }
    )
    sizes = (folder / "encode-cases.txt").read_text(encoding="utf-8-sig").split()
    report["encode"] = [
        judge_encode(
            folder, size, load(path) if (path := folder / f"encode-{size}.json").exists() else {}
        )
        for size in sizes
    ]
    names = (folder / "display-cases.txt").read_text(encoding="utf-8-sig").split()
    report["display"] = [
        judge_display(name, load(path) if (path := folder / f"{name}.json").exists() else {})
        for name in names
    ]
    names = (folder / "drag-cases.txt").read_text(encoding="utf-8-sig").split()
    report["drag"] = [
        judge_drag(name, load(path) if (path := folder / f"{name}.json").exists() else {})
        for name in names
    ]
    failures = (
        [f"sound: {text}" for text in report["sound"]["failures"]]
        + [f"memory: {text}" for text in report["memory"]["failures"]]
        + [f"encode {case['size']}: {text}" for case in report["encode"] for text in case["failures"]]
        + [f"{case['name']}: {text}" for case in report["display"] for text in case["failures"]]
        + [f"{case['name']}: {text}" for case in report["drag"] for text in case["failures"]]
    )
    report["failures"] = failures
    (folder / "report.json").write_text(
        json.dumps(report, ensure_ascii=False, indent=1), encoding="utf-8"
    )
    summary = {
        "sound_max_offset_ms": report["sound"].get("max_offset_ms"),
        "lead_before_picture_ms": (report["sound"].get("measured") or {}).get("lead_before_picture_ms"),
        "volume_db": report["sound"].get("volume_db"),
        "memory": {
            seconds: run_.get("save_peak") for seconds, run_ in report["memory"]["measured"].items()
        },
        "encode": {
            case["size"]: {
                key: case["measured"].get(key) for key in ("saved", "save_ms", "mp4", "error")
            }
            for case in report["encode"]
        },
        "display": {case["name"]: case["errors_px"] for case in report["display"]},
        "drag": {
            group["name"]: {
                case["name"]: {
                    key: case[key]
                    for key in ("held", "after", "recording", "region_before", "after_region")
                    if key in case
                }
                for case in group["cases"]
            }
            for group in report["drag"]
        },
    }
    print(json.dumps(summary, ensure_ascii=False, indent=1))
    for text in failures:
        print("FAIL", text)
    print(f"{len(failures)} failures")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main(Path(sys.argv[1])))
