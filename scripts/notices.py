"""Collect bundled license/notice files for locked Windows dependencies (conservative; includes build dependencies).
Run after building: python scripts/notices.py. Does not change dependency licenses.
"""
import json, os, pathlib, subprocess, shutil, sys, re
root=pathlib.Path(__file__).resolve().parents[1]; env=dict(os.environ)
tool=root/".toolchain"; exe="cargo"
if (tool/"cargo/bin/cargo.exe").exists():
    env["CARGO_HOME"]=str(tool/"cargo");env["RUSTUP_HOME"]=str(tool/"rustup");exe=str(tool/"cargo/bin/cargo.exe")
meta=json.loads(subprocess.check_output([exe,"metadata","--format-version","1","--locked","--offline","--filter-platform","x86_64-pc-windows-msvc"],cwd=root,env=env,encoding="utf-8"))
pkgs={p["id"]:p for p in meta["packages"]};nodes={x["id"]:x for x in meta["resolve"]["nodes"]}
seen=set();stack=list(meta["workspace_members"])
while stack:
    i=stack.pop()
    if i in seen:continue
    seen.add(i);stack.extend(x["pkg"] for x in nodes.get(i,{}).get("deps",[]))
version=re.search(r'^version\s*=\s*"([^"]+)"', (root/"Cargo.toml").read_text("utf-8"), re.M).group(1)
if len(sys.argv)!=2:raise SystemExit("Usage: python scripts/notices.py <release or development snapshot directory>")
dist=pathlib.Path(sys.argv[1]).resolve()
if root not in dist.parents:raise ValueError("Notices target must be within the project")
dist.mkdir(parents=True,exist_ok=True)
missing=[];heads=[];texts={}
import hashlib
for p in sorted((pkgs[i] for i in seen if i in pkgs and pkgs[i]["source"]),key=lambda p:(p["name"],p["version"])):
    d=pathlib.Path(p["manifest_path"]).parent
    files=[f for f in d.iterdir() if f.is_file() and f.name.upper().startswith(("LICENSE","LICENCE","COPYING","NOTICE","COPYRIGHT","UNLICENSE"))]
    for libdir in ("LICENSES","licenses"):
        ld=d/libdir
        if ld.is_dir():files.extend(f for f in ld.iterdir() if f.is_file() and f.suffix.lower() in (".txt",".md",""))
    if p.get("license_file"):files.append(d/p["license_file"])
    supplement=root/"third_party"/"licenses"/(p["name"]+"-"+p["version"])
    if supplement.is_dir():files.extend(f for f in supplement.iterdir() if f.is_file())
    names=[];ident=p["name"]+" "+p["version"]
    for f in sorted(set(files)):
        if not f.is_file() or f.stat().st_size>600000:continue
        text=f.read_text("utf-8",errors="replace").replace("\r\n","\n").strip()
        h=hashlib.sha256(text.encode()).hexdigest()[:14];texts[h]=text;names.append(f.name+"@"+h)
    if not names:missing.append(ident)
    heads.append(ident+" | "+str(p.get("license") or "see distribution")+" | "+str(p.get("repository") or "https://crates.io/crates/"+p["name"])+" | "+", ".join(names))
out=dist/"THIRD_PARTY_NOTICES.txt"
with out.open("w",encoding="utf-8") as f:
    f.write("DoRelay Windows preview (Cargo "+version+") | dependency inventory and included upstream notices\nCollects metadata and available upstream license texts; not a legal compatibility certification.\nUnresolved notices: "+str(len(missing))+"\n\n")
    f.write("\n".join(heads));f.write("\n\n--- LICENSE TEXTS ---\n")
    for h,text in sorted(texts.items()):f.write("\n["+h+"]\n"+text+"\n")
    f.write("\n--- Unresolved license texts (must be zero for release) ---\n"+"\n".join(missing)+"\n")
print(len(heads),"packages;",len(texts),"distinct notices;",len(missing),"without local root text")
