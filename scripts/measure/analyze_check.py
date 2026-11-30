"""analyze.py가 소리 어긋남과 일시정지 중 소리를 잡아내는지, ffmpeg로 만든 영상으로 확인한다."""

import array
import json
import math
import subprocess
import sys
import tempfile
import wave
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import analyze  # noqa: E402


def make(path, delay_ms, leak):
    """1초와 2초에 번쩍이고, 소리는 delay_ms 늦게 낸다. leak이면 번쩍임 없는 소리를 하나 더 낸다."""
    sounds = [(500, 1 + delay_ms / 1000), (650, 2 + delay_ms / 1000)]
    if leak:
        sounds.append((800, 3))
    samples = array.array("h", bytes(2 * 4 * analyze.RATE))
    for hz, at in sounds:
        first = round(at * analyze.RATE)
        for index in range(analyze.RATE // 10):
            samples[first + index] = int(16_000 * math.sin(index * hz * math.tau / analyze.RATE))
    with wave.open(str(path / "tone.wav"), "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(analyze.RATE)
        out.writeframes(samples.tobytes())
    # 30fps 4초. 30, 60번째 프레임부터 3장씩 희다.
    frames = b"".join(
        bytes([255 if index % 30 < 3 and index // 30 in (1, 2) else 0]) * (64 * 64)
        for index in range(120)
    )
    (path / "video.raw").write_bytes(frames)
    subprocess.run(
        [
            "ffmpeg", "-nostdin", "-v", "error", "-y",
            "-f", "rawvideo", "-pix_fmt", "gray", "-s", "64x64", "-r", "30",
            "-i", str(path / "video.raw"), "-i", str(path / "tone.wav"),
            "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", str(path / "sound.mp4"),
        ],
        check=True,
        stdin=subprocess.DEVNULL,
        timeout=120,
    )


def judge(delay_ms, leak):
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        make(folder, delay_ms, leak)
        tones = [
            {"frequency": 500, "paused": False, "expected_ms": 1000},
            {"frequency": 650, "paused": False, "expected_ms": 2000},
            {"frequency": 800, "paused": True, "expected_ms": 3000},
        ]
        return analyze.judge_sound(folder, {"tones": tones, "audio": {"status": "off"}})


def main():
    good = judge(0, False)
    late = judge(150, False)
    leaked = judge(0, True)
    print(json.dumps([good["max_offset_ms"], late["max_offset_ms"], leaked["failures"]]))
    assert good["failures"] == [], good["failures"]
    assert good["max_offset_ms"] <= 40
    assert any("어긋남" in text for text in late["failures"]), late["failures"]
    assert any("일시정지" in text for text in leaked["failures"]), leaked["failures"]
    print("analyze check ok")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
