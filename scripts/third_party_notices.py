#!/usr/bin/env python3
"""THIRD_PARTY_NOTICES.md를 다시 만든다. 저장소 루트에서 `python3 scripts/third_party_notices.py`.

윈도우 배포본에 링크되는 크레이트의 라이선스 파일 원문을 모은다.
"""

import json
import pathlib
import subprocess

TARGET = "x86_64-pc-windows-msvc"
PREFIXES = ("license", "licence", "copying", "notice", "unlicense", "copyright")
FONT_LICENSE = pathlib.Path("app/assets/fonts/OFL.txt")
FONT_ROW = (
    "| Pretendard | 1.309 | SIL OFL 1.1 "
    "| https://github.com/orioncactus/pretendard/releases/tag/v1.3.9 |"
)
HEADER = """# 서드파티 고지

퀵캠 배포본에 들어가는 글꼴, Rust 크레이트와 그 라이선스입니다. 이 파일은
`scripts/third_party_notices.py`가 만듭니다.

## 참고한 프로젝트

녹화 무음 채우기와 Media Foundation Sink Writer로 mp4를 쓰는 방식은
[winshotx](https://github.com/MuniBond/winshotx)(MIT, Copyright (c) 2026 munir)를 참고했습니다.
코드를 옮기지는 않았습니다.
"""


def fonts():
    """실행 파일에 든 글꼴과 그 라이선스 원문."""
    license_text = FONT_LICENSE.read_text(encoding="utf-8").rstrip("\n")
    return [
        "## 글꼴\n",
        "| 글꼴 | 판 | 라이선스 | 출처 |",
        "|---|---|---|---|",
        FONT_ROW,
        f"\n````text\n{license_text}\n````\n",
    ]


def metadata():
    return json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET]
        )
    )


def shipped(data):
    """quickcam에서 일반 의존으로 닿는 패키지(빌드와 시험 전용은 뺀다)."""
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    root = next(p["id"] for p in data["packages"] if p["name"] == "quickcam")
    seen, queue = {root}, [root]
    while queue:
        for dependency in nodes[queue.pop()]["deps"]:
            if any(kind["kind"] is None for kind in dependency["dep_kinds"]):
                if dependency["pkg"] not in seen:
                    seen.add(dependency["pkg"])
                    queue.append(dependency["pkg"])
    members = set(data["workspace_members"])
    return sorted(
        (p for p in data["packages"] if p["id"] in seen - members),
        key=lambda p: (p["name"], p["version"]),
    )


def main():
    packages = shipped(metadata())
    texts = {}
    lines = [HEADER, *fonts(), "## 크레이트\n", "| 크레이트 | 판 | 라이선스 |", "|---|---|---|"]
    for package in packages:
        name = f"{package['name']} {package['version']}"
        lines.append(f"| {package['name']} | {package['version']} | {package['license']} |")
        folder = pathlib.Path(package["manifest_path"]).parent
        for path in sorted(folder.iterdir()):
            if path.is_file() and path.name.lower().startswith(PREFIXES):
                text = path.read_text(encoding="utf-8", errors="replace").strip()
                text = "\n".join(line.rstrip() for line in text.splitlines())
                # 줄바꿈만 다른 같은 원문은 한 번만 싣는다.
                texts.setdefault(" ".join(text.split()), (text, []))[1].append(name)
    lines.append("\n## 라이선스 원문\n")
    for text, names in sorted(texts.values(), key=lambda item: item[1]):
        lines.append(f"### {', '.join(dict.fromkeys(names))}\n")
        lines.append(f"````text\n{text}\n````\n")
    pathlib.Path("THIRD_PARTY_NOTICES.md").write_text(
        "\n".join(lines), encoding="utf-8", newline="\n"
    )
    print(f"{len(packages)} crates, {len(texts)} license texts")


if __name__ == "__main__":
    main()
