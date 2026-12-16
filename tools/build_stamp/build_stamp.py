# build_stamp.py -- vendored port of the house build-stamp generator.
# Standard: C:\Projects-local\_agent-commons\reference\build-stamp-standard.md
#   python tools/build_stamp/build_stamp.py           -> writes build-stamp.json at repo root
#   python tools/build_stamp/build_stamp.py --print   -> prints the stamp only
# Must produce byte-identical stamps to build.rs and the JS/Python reference ports.
import json, os, re, subprocess, sys
from pathlib import Path

HERE = Path(__file__).parent
ROOT = HERE.parent.parent
EMOJI_LIST = [
  '🦑','🐙','🦐','🦀','🐡','🐠','🐟','🐬','🐳','🐋','🦈','🐊','🐢','🦎','🐍','🦖',
  '🦕','🐉','🦩','🦚','🦜','🦉','🦅','🐧','🐦','🐤','🦆','🦢','🕊','🦇','🐺','🦊',
  '🦝','🐱','🦁','🐯','🐴','🦄','🦓','🦌','🐮','🐷','🐗','🐫','🦙','🦒','🐘','🦏',
  '🐭','🐹','🐰','🐿','🦔','🦥','🦦','🦨','🐾','🦋','🐌','🐛','🐜','🐝','🐞','🦗',
  '🌵','🌲','🌳','🌴','🌱','🍀','🍁','🍄','🌰','🦂','🌸','🌼','🌻','🌙','⭐','🔥',
  '❄','🌈','💧','🌊','⚡','☄','🪐','🌍','🍎','🍊','🍋','🍉','🍇','🍓','🍒','🍑',
  '🥝','🍍','🥥','🌽','🥕','🥭','🌶','🧀','🍰','🍩','🍪','🍫','🍬','🍭','☕','🍵',
  '⚓','🚀','🛸','🎈','🎲','🧭','🔑','💎','🔔','🎁','🪁','🎯','🧩','🎸','🎺','🥁',
]

WORD_LIST = [w.strip() for w in (HERE / "bip39-1024.txt").read_text(encoding="utf8").splitlines() if w.strip()]

def derive_stamp(sha: str, date: str, version=None) -> dict:
    full = sha.lower()
    assert len(full) == 40 and all(c in "0123456789abcdef" for c in full), f"not a 40-hex sha: {sha}"
    emoji = EMOJI_LIST[int(full[0:8], 16) % len(EMOJI_LIST)]
    codeword = WORD_LIST[int(full[8:16], 16) % len(WORD_LIST)].upper()
    short = full[0:6]
    ver = version.strip() if version else ""
    prefix = f"v{ver} " if ver else ""
    return {"sha": full, "shortSha": short, "date": date, "version": ver or None, "emoji": emoji,
            "codeword": codeword, "stamp": f"{prefix}{emoji} {codeword} · {short} · {date}"}

def _git(args): return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()

def _resolve_version():
    if os.environ.get("BUILD_STAMP_VERSION"): return os.environ["BUILD_STAMP_VERSION"]
    toml = ROOT / "Cargo.toml"
    if toml.exists():
        m = re.search(r'(?m)^version\s*=\s*"([^"]+)"', toml.read_text(encoding="utf8"))
        if m: return m.group(1)
    return None

if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sha = _git(["rev-parse", "HEAD"]); date = _git(["show", "-s", "--format=%cd", "--date=short", "HEAD"])
    stamp = derive_stamp(sha, date, _resolve_version())
    if "--print" in sys.argv: print(stamp["stamp"])
    else: (ROOT / "build-stamp.json").write_text(json.dumps(stamp, indent=2) + "\n", encoding="utf8"); print("[build-stamp]", stamp["stamp"])
