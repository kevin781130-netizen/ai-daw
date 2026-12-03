"""Optional, operator-run AgentDAW library discovery only; no DAW edits or GPL code."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

PIN = "e26934e6bd7b7fc112049324202633f47bb94394"

def build_query(root, query, limit):
    root = Path(root).resolve(strict=True)
    script = root / "studio.py"
    if not script.is_file() or not script.resolve().is_relative_to(root):
        raise ValueError("invalid trusted AgentDAW checkout")
    if not isinstance(query, str) or not query.strip() or len(query) > 200 or not 1 <= limit <= 100:
        raise ValueError("query required; limit 1..100")
    return [sys.executable, str(script), "library", "--query", query, "--limit", str(limit)]

def run(root, query, limit):
    if os.name != "nt":
        raise ValueError("pinned AgentDAW supports Windows x64 only")
    root = Path(root).resolve(strict=True)
    args = build_query(root, query, limit)
    # The operator must choose a trusted checkout and installed Python environment.
    # The tracked commit/dirty checks are not a sandbox or dependency attestation.
    def git(*argv):
        return subprocess.run(["git", "-C", str(root), *argv], shell=False,
            capture_output=True, text=True, timeout=15, check=True).stdout.strip()
    if git("rev-parse", "HEAD") != PIN or git("status", "--porcelain", "--untracked-files=normal"):
        raise ValueError("AgentDAW source lock mismatch or dirty checkout")
    p = subprocess.run(args, cwd=root, shell=False, capture_output=True, timeout=60, check=True)
    if len(p.stdout) > 2_000_000:
        raise ValueError("catalog response exceeds limit")
    data = json.loads(p.stdout.decode("utf-8"))
    if not isinstance(data, (dict, list)):
        raise ValueError("unexpected catalog response")
    return {"status": "catalog_only", "source_commit": PIN, "result": data,
            "note": "No patch loaded into AI DAW; verify library, license and patch manually."}

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--checkout", required=True)
    p.add_argument("--query", required=True)
    p.add_argument("--limit", type=int, default=25)
    p.add_argument("--acknowledge-trusted-checkout", action="store_true")
    a = p.parse_args()
    if not a.acknowledge_trusted_checkout:
        p.error("explicit operator acknowledgement required")
    try:
        print(json.dumps(run(a.checkout, a.query, a.limit), ensure_ascii=False, allow_nan=False))
    except (ValueError, OSError, subprocess.SubprocessError) as e:
        p.error(str(e))

if __name__ == "__main__":
    main()
