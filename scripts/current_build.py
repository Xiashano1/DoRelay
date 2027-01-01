"""Locate the current canonical build without hard-coded version numbers."""
from pathlib import Path
import re

def build_dir(root: Path) -> Path:
    manifest = (root / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r'^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"', manifest, re.M)
    if not match:
        raise ValueError("Missing workspace version")
    return root / "dist" / ("v" + match.group(1))
