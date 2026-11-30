"""analyze.py가 소리 어긋남과 일시정지 중 소리를 잡아내는지, ffmpeg로 만든 영상으로 확인한다."""

import json
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import analyze  # noqa: E402


def make(path, delay_ms, leak):
    """1초와 2초에 번쩍이고, 소리는 delay_ms 늦게 낸다. leak이면 번쩍임 없는 소리를 하나 더 낸다."""
    # geq는 시각을 대문자 T로 받는다.
    flash = "between(T,1,1.1)+between(T,2,2.1)"
    sounds = [(500, 1 + delay_ms / 1000), (650, 2 + delay_ms / 1000)]
    if leak:
        sounds.append((800, 3))
    tone = "+".join(
        f"0.5*sin(2*PI*{hz}*t)*between(t,{at},{at + 0.1})" for hz, at in sounds
    )
    subprocess.run(
        [
            "ffmpeg", "-nostdin", "-v", "error", "-y",
            "-f", "lavfi", "-i", "color=black:size=64x64:rate=30:duration=4",
            "-f", "lavfi", "-i", f"aevalsrc='{tone}':sample_rate=48000:duration=4",
            "-vf", f"geq=lum='if({flash},255,0)':cb=128:cr=128",
            "-c:a", "aac", "-b:a", "192k", "-t", "4", str(path / "sound.mp4"),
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
