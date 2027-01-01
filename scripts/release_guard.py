"""Privacy/packaging gate. Never inspect a live database; reject unsafe names before reading.

`tree` checks the exact Git commit or staged index, not ignored developer files.
`packages` checks unsigned release data, payload names and hashes (not code signing).
"""
import argparse
import hashlib
from functools import lru_cache
import os
import re
import struct
import subprocess
import zipfile
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parents[1]
IMAGE_NAMES = {"habits", "habits-zh", "drawer-en", "drawer-zh", "today", "dark", "week", "month", "year", "settings", "lists"}
ROOT_NAMES = set(".gitignore Cargo.toml Cargo.lock README.md README.zh-CN.md LICENSE LICENSE.md THIRD_PARTY.md MCP-QUICKSTART.md DoRelay-Dev.cmd".split())
BAD_ROOTS = {"dist", "test-out", "target", ".toolchain", ".env", ".git", "backups", "__pycache__"}
BAD_SUFFIX = re.compile(r"\.(db|sqlite3?|db-wal|exe|dll|pdb|log|env|pem|pfx|key|msi|zip|tmp|bak)(?:[-.].*)?$", re.I)
TOKENS = (rb"(?:github_pat_[A-Za-z0-9_]{40,}|gh[pousr]_[A-Za-z0-9]{30,}|sk-(?:proj-)?[A-Za-z0-9_-]{35,}|AKIA[0-9A-Z]{16})", rb"-----BEGIN (?:RSA |EC |OPENSSH |DSA )?PRIVATE KEY-----")
GENERIC_PROFILES = {"default", "user", "public", "user name", "username", "runneradmin"}
TEXT_LIMIT = 3_000_000


def fail(label, name):
    raise SystemExit(f"RELEASE BLOCKED [{label}]: {name}")  # names only; never print matches


def git(*a):
    return subprocess.check_output(["git", *a], cwd=ROOT)


def source_ok(path):
    p = PurePosixPath(path)
    if not path or p.is_absolute() or ":" in path or "\\" in path or any(x.casefold() in BAD_ROOTS or x in (".", "..") for x in p.parts):
        return False
    if BAD_SUFFIX.search(p.name) or p.name.startswith(".env"):
        return False
    if len(p.parts) == 1:
        return path in ROOT_NAMES
    if path == ".github/workflows/release.yml":
        return True
    if p.parent.as_posix() == "docs/images":
        return p.name in {n + ".png" for n in IMAGE_NAMES}
    if p.parts[0] in {"docs", "skills"}:
        return p.suffix == ".md"
    if p.parts[0] == "scripts":
        return len(p.parts) == 2 and p.suffix in {".py", ".ps1"}
    if p.parts[0] == "crates":
        return (p.suffix in {".rs", ".toml", ".slint"} or
                (p.parent.as_posix() == "crates/desktop/assets" and p.name in {"dorelay.png","dorelay.ico","dorelay-64.rgba","dorelay.rc","dorelay.svg"}))
    return p.parts[0] == "LICENSES" or p.parts[:2] == ("third_party", "licenses")


@lru_cache(maxsize=1)
def public_svg_names():
    """Return only the authenticated upstream attribute table, or no exception."""
    import tarfile
    import tomllib
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text("utf8"))
    pkg = next((p for p in lock["package"] if p["name"] == "usvg" and p["version"] == "0.45.1"
                and p.get("source") == "registry+https://github.com/rust-lang/crates.io-index"), None)
    if not pkg:
        return b""
    cache = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo") / "registry" / "cache"
    for crate in cache.glob("*/usvg-0.45.1.crate"):
        with crate.open("rb") as f:
            if hashlib.file_digest(f, "sha256").hexdigest() != pkg["checksum"]:
                continue
        with tarfile.open(crate, "r:gz") as archive:
            content = archive.extractfile("usvg-0.45.1/src/parser/svgtree/names.rs").read()
        names = re.findall(rb'\("([^"]+)",\s*AId::', content)
        if b"mask-border-source" in names:
            return b"".join(names[names.index(b"mask-border-source"):])
    return b""


PUBLIC_FLAG_RUNS = (b"task"+b"--preview-settings"+b"--preview-wide"+b"--preview-live",
                    b"task"+b"--preview-settings-scroll-probe"+b"--preview-note-wheel")


def public_linker_literal(name, payload, match):
    """Only the complete CLI flag sequence or verified SVG table bytes in the desktop EXE."""
    if name != "dorelay.exe" or match.start() < 2 or not match.group().startswith(b"sk-"):
        return False
    word = payload[match.start()-2:match.end()]
    if word in PUBLIC_FLAG_RUNS:
        return True
    if not word.startswith(b"mask-border-source") or not 64 <= len(word) <= 8192:
        return False
    return public_svg_names().startswith(word)


def nul_separated_public_tail(name, raw, joined, match):
    """Prove the old NUL-stripping scan joined a known entire C string to unrelated bytes."""
    if name != "dorelay.exe" or match.start() < 2 or not match.group().startswith(b"sk-"):
        return False
    word_start = match.start() - 2
    word = joined[word_start:match.end()]
    heads = PUBLIC_FLAG_RUNS
    if word.startswith(b"mask-border-source"):
        svg = public_svg_names()
        if svg:
            heads = (svg,)
    for head in heads:
        # Never excuse an unknown token, or more than a few linker padding/suffix bytes.
        if not word.startswith(head) or not 1 <= len(word) - len(head) <= 16:
            continue
        needle = head + bytes(1)
        start = raw.find(needle)
        while start >= 0:
            # The proof must identify this particular match, not a similar string elsewhere.
            if start - raw.count(bytes(1), 0, start) == word_start:
                return True
            start = raw.find(needle, start + 1)
    return False


def encoded_payloads(data):
    yield "ASCII", data
    if bytes(1) in data:
        # Scan real UTF-16 code units without silently deleting unrelated binary bytes.
        for m in re.finditer(rb"(?:[ -~]\x00){6,}", data):
            yield "UTF16LE", m.group()[::2]
        for m in re.finditer(rb"(?:\x00[ -~]){6,}", data):
            yield "UTF16BE", m.group()[1::2]
        # Keep the previous conservative heuristic too, with narrowly proven false positives.
        yield "NUL-joined", data.replace(bytes(1), b"")


def inspect_encodings(name, data):
    verified_joins = 0
    for encoding, payload in encoded_payloads(data):
        for pat in TOKENS:
            for match in re.finditer(pat, payload):
                if public_linker_literal(name, payload, match):
                    continue
                if encoding == "NUL-joined" and nul_separated_public_tail(name, data, payload, match):
                    verified_joins += 1
                    continue
                # Only classification, length and fingerprint are logged. Never include match bytes.
                fingerprint = hashlib.sha256(match.group()).hexdigest()[:12]
                pos = match.start()
                family = "sk" if match.group().startswith(b"sk-") else "other"
                prefix = payload[max(0,pos-2):pos]
                context = {b"ta":"task",b"ma":"mask"}.get(prefix,"other")
                fail(f"possible credential {fingerprint} {encoding}/{family}/{context}/{len(match.group())}", name)
        for m in re.finditer(rb"(?i)\b[A-Z]:[/\\]+Users[/\\]+([\w.-]+)[/\\]+", payload):
            if m.group(1).decode("ascii","ignore").casefold() not in GENERIC_PROFILES:
                fail("user profile path",name)
    if verified_joins:
        print(f"PASS: {name}: {verified_joins} linker-only matches proven NUL-separated from complete public literals.")


def privacy(name, data):
    # A runner's install path is not a developer secret. Local private checkout,
    # profile and toolchain roots must never be copied to public releases.
    markers = [] if os.getenv("GITHUB_ACTIONS") == "true" else [str(Path.home()), str(ROOT), os.getenv("CARGO_HOME",""), os.getenv("RUSTUP_HOME","")]
    # Detect Windows user directories in ASCII and UTF-16LE binaries irrespective of origin.
    plain = data.lower()
    for value in markers:
        for variant in {value, value.replace("\\", "/"), value.replace("\\", "\\\\")}:
            if len(variant) > 4 and any(variant.lower().encode(enc) in plain for enc in ("utf-8", "utf-16-le")):
                fail("private machine path",name)
    inspect_encodings(name, data)


def png(name, data):
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        fail("not a PNG", name)
    off = 8
    while off + 12 <= len(data):
        length = struct.unpack(">I", data[off:off+4])[0]
        kind = data[off+4:off+8]; off += 12 + length
        if kind in {b"eXIf",b"tEXt",b"zTXt",b"iTXt", b"tIME"} or off > len(data):
            fail("screenshot contains metadata or a bad chunk",name)
        if kind == b"IEND":
            if off != len(data): fail("trailing PNG data",name)
            return
    fail("incomplete PNG", name)


def tree(ref):
    staged = ref == ":index"
    work = ref == ":worktree"
    if work:
        records = [(s.decode(),None) for s in git("ls-files","--cached","--others","--exclude-standard","-z").split(b"\x00") if s]
    else:
        raw = git("ls-files","--stage","-z") if staged else git("ls-tree","-r","-z",ref)
        records = []
        for row in raw.split(b"\x00"):
            if not row: continue
            meta,name = row.split(b"\t",1); parts = meta.split(); n=name.decode()
            if parts[0] not in (b"100644",b"100755") or (staged and parts[2]!=b"0"):
                fail("symlink, submodule or unmerged entry",n)
            records.append((n,(parts[1] if staged else parts[2]).decode()))
    for name, _ in records:
        if not source_ok(name): fail("not a public source path",name)
    count = 0
    for name, oid in records:
        if work and ((ROOT/name).is_symlink() or not (ROOT/name).is_file()): fail("not a regular source file", name)
        b = (ROOT/name).read_bytes() if work else git("cat-file","blob",oid)
        if len(b)>TEXT_LIMIT: fail("review oversized entry",name)
        privacy(name,b)
        if name.endswith(".png"): png(name,b)
        count += len(b)
    print(f"PASS: {ref}: {len(records)} public files, {count} bytes; path, blob and screenshot metadata checks passed.")


def source_archive(asset, top):
    """Check every entry belongs to the tagged Git tree, vendor input or the generated Cargo source redirect."""
    import json
    import tomllib
    from collections import defaultdict
    tracked = {}
    for row in git("ls-tree","-r","-z","HEAD").split(b"\x00"):
        if row:
            meta, path = row.split(b"\t",1)
            tracked[path.decode()] = meta.split()[2].decode()
    lock = tomllib.loads(git("cat-file","blob",tracked["Cargo.lock"]).decode())
    expected = {p["name"]+"-"+p["version"]:p["checksum"] for p in lock["package"] if p.get("source","").startswith("registry+") and "checksum" in p}
    actual = set(); groups = defaultdict(dict); package_hash = {}; declared = {}
    with zipfile.ZipFile(asset) as z:
        if len(z.namelist())!=len(set(z.namelist())): fail("duplicate source files",asset.name)
        for item in z.infolist():
            raw = item.filename
            if not raw.startswith(top+"/") or "\\" in raw or ":" in raw:
                fail("unsafe source path",asset.name)
            path = raw[len(top)+1:]
            if any(s in {"",".",".."} for s in path.split("/")):
                fail("unsafe source entry",asset.name)
            if path == ".cargo/config.toml":
                cfg=tomllib.loads(z.read(item).decode("utf-8-sig"))
                if cfg!={"source":{"crates-io":{"replace-with":"vendored-sources"},"vendored-sources":{"directory":"vendor"}}}: fail("unexpected Cargo configuration",asset.name)
                actual.add(path)
            elif path in tracked:
                payload=z.read(item); canonical=git("cat-file","blob",tracked[path])
                if payload!=canonical and not (b"\x00" not in payload and payload.replace(b"\r\n",b"\n")==canonical.replace(b"\r\n",b"\n")):
                    fail("source archive differs from tag",path)
                actual.add(path)
            elif path.startswith("vendor/"):
                parts=path.split("/",2)
                if len(parts)!=3 or parts[1] not in expected: fail("unlisted dependency",parts[1])
                name,rel=parts[1:]
                with z.open(item) as f:
                    if rel==".cargo-checksum.json":
                        record=json.load(f); package_hash[name]=record["package"]; declared[name]=record["files"]
                    else:
                        groups[name][rel]=hashlib.file_digest(f,"sha256").hexdigest()
            else:
                fail("unexpected corresponding-source file",path)
    if actual!=set(tracked)|{".cargo/config.toml"}: fail("tracked sources missing",asset.name)
    if package_hash!=expected or dict(groups)!=declared: fail("vendored dependencies differ from Cargo checksums",asset.name)
    print(f"PASS: {len(tracked)} tagged files, offline configuration and {len(expected)} locked vendor packages.")


def packages(out, partial):
    v = re.fullmatch(r"packages-v(\d+\.\d+\.\d+)",out.name)
    if not v: fail("invalid package directory name",str(out.name))
    pre = "DoRelay-v"+v[1]; names = {pre+x for x in ("-windows-x64.msi","-windows-x64-portable.zip","-mcp-windows-x64.zip")}
    src = pre+"-corresponding-source.zip"
    if not partial: names.add(src)
    declared = {}
    for line in (out/"SHA256SUMS.txt").read_text("utf-8-sig").splitlines():
        m=re.fullmatch(r"([a-fA-F0-9]{64})  ([A-Za-z0-9.-]+)",line)
        if not m or m[2] in declared: fail("invalid checksum manifest entry","SHA256SUMS.txt")
        declared[m[2]]=m[1].lower()
    if set(declared)!=names or {p.name for p in out.iterdir()}!=names|{"SHA256SUMS.txt"}: fail("release asset set mismatch",out.name)
    for name in sorted(names):
        asset=out/name
        with asset.open("rb") as f: digest=hashlib.file_digest(f,"sha256").hexdigest()
        if digest!=declared[name]: fail("SHA-256 mismatch",name)
        if name==src:
            source_archive(asset,src[:-4]); continue
        if not name.endswith(".zip"): continue
        with zipfile.ZipFile(asset) as z:
            if z.testzip() is not None: fail("damaged ZIP",name)
            seen=set()
            for item in z.namelist():
                f=PurePosixPath(item)
                top=pre+("-windows-x64" if "portable" in name else "-mcp-windows-x64")
                if f.is_absolute() or "\\" in item or ":" in item or ".." in f.parts or len(f.parts)<2 or f.parts[0]!=top: fail("unsafe ZIP path",name)
                rel="/".join(f.parts[1:])
                if rel in seen: fail("duplicate file",name)
                seen.add(rel)
                if rel not in {"dorelay.exe","dorelay-mcp.exe","THIRD_PARTY_NOTICES.txt"} and not source_ok(rel): fail("unexpected package file",rel)
                data=z.read(item); privacy(rel,data)
                if rel.endswith(".png"): png(rel,data)
                if rel=="THIRD_PARTY_NOTICES.txt" and b"Unresolved notices: 0" not in data: fail("notices incomplete",rel)
            required={"dorelay-mcp.exe","MCP-QUICKSTART.md","skills/dorelay-planner/SKILL.md","docs/MCP.md","docs/MCP.zh-CN.md","LICENSE","LICENSE.md","LICENSES/GPL-3.0-only.txt","LICENSES/Apache-2.0.txt","THIRD_PARTY.md","THIRD_PARTY_NOTICES.txt"}
            if "portable" in name: required.update({"dorelay.exe","README.md","README.zh-CN.md","docs/BUILD.md","docs/images/habits.png","docs/images/habits-zh.png","docs/images/lists.png","docs/images/settings.png","docs/images/drawer-en.png","docs/images/drawer-zh.png",f"docs/RELEASE-v{v[1]}.md"})
            if required!=seen: fail("payload differs from exact release allowlist",name)
    print(f"PASS: {len(names)} named download hashes, ZIP contents, notices and privacy checks.")


if __name__=="__main__":
    p=argparse.ArgumentParser(); sub=p.add_subparsers(dest="mode",required=True)
    t=sub.add_parser("tree"); t.add_argument("ref",nargs="?",default="HEAD")
    a=sub.add_parser("packages"); a.add_argument("output",type=Path); a.add_argument("--without-source",action="store_true")
    args=p.parse_args()
    if args.mode=="tree": tree(args.ref)
    else: packages(args.output,args.without_source)
