"""Fetch missing license texts only from exact upstream Git commits in Cargo metadata.
Run by a maintainer when updating dependencies; commit the resulting public notices.
"""
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
import json, re, subprocess, urllib.request
root=Path(__file__).resolve().parents[1]
target=root/'third_party'/'licenses'
meta=json.loads(subprocess.check_output(['cargo','metadata','--format-version','1','--locked','--offline','--filter-platform','x86_64-pc-windows-msvc'],cwd=root,encoding='utf-8'))
pkgs={p['id']:p for p in meta['packages']}
nodes={x['id']:x for x in meta['resolve']['nodes']}
seen=set();stack=list(meta['workspace_members'])
while stack:
    i=stack.pop()
    if i in seen:continue
    seen.add(i);stack.extend(x['pkg'] for x in nodes.get(i,{}).get('deps',[]))
def get(url):
    req=urllib.request.Request(url,headers={'User-Agent':'DoRelay-release-license-audit','Accept':'application/vnd.github+json'})
    with urllib.request.urlopen(req,timeout=25) as r:return r.read()
def missing(p):
    d=Path(p['manifest_path']).parent
    return not any(f.is_file() and f.name.upper().startswith(('LICENSE','LICENCE','COPYING','NOTICE','COPYRIGHT','UNLICENSE')) for f in d.iterdir()) and not any((d/x).is_dir() for x in ('LICENSES','licenses')) and not p.get('license_file')
def process(p):
    name=p['name'];version=p['version'];ident=f'{name}-{version}'
    d=Path(p['manifest_path']).parent
    vcs=json.loads((d/'.cargo_vcs_info.json').read_text())
    sha=vcs['git']['sha1']
    if not re.fullmatch('[0-9a-f]{40}',sha):raise RuntimeError('bad sha')
    repo=p.get('repository') or ('https://github.com/etemesi254/zune-image' if name=='zune-core' else '')
    match=re.search(r'https://github\.com/([^/]+/[^/]+)',repo)
    if not match:raise RuntimeError('missing repository')
    slug=match.group(1).removesuffix('.git')
    # List upstream files once at the precise crate publication commit.
    tree=json.loads(get(f'https://api.github.com/repos/{slug}/git/trees/{sha}?recursive=1'))['tree']
    base=Path(vcs.get('path_in_vcs',''))
    parts=[];parents=[base]+list(base.parents)
    def is_license(path):
        pp=Path(path)
        return pp.name.upper().startswith(('LICENSE','LICENCE','COPYING','NOTICE','COPYRIGHT','UNLICENSE')) or (pp.parent.name.lower()=='licenses' and pp.suffix.lower() in ('.txt','.md',''))
    for candidate in parents:
        level=[x['path'] for x in tree if x['type']=='blob' and x.get('size',0)<600000 and is_license(x['path']) and (Path(x['path']).parent==candidate or Path(x['path']).parent==candidate/'LICENSES' or Path(x['path']).parent==candidate/'licenses')]
        if level:
            parts=sorted(set(level))
            break
    if not parts and name=='dwrote' and p['license']=='MPL-2.0':
        # This upstream source includes Mozilla's MPL notice in its file headers
        # rather than shipping a license file. Include the canonical SPDX text.
        dst=target/ident;dst.mkdir(parents=True,exist_ok=True)
        url='https://raw.githubusercontent.com/spdx/license-list-data/v3.26.0/text/MPL-2.0.txt'
        (dst/'00-MPL-2.0.txt').write_bytes(get(url))
        (dst/'PROVENANCE.txt').write_text(f'{name} {version} | MPL-2.0 declared in Cargo metadata and upstream file headers at {sha}\n00-MPL-2.0.txt | {url}\n',encoding='utf-8')
        return ident,1
    if not parts:raise RuntimeError('no upstream root license')
    dst=target/ident;dst.mkdir(parents=True,exist_ok=True)
    records=[]
    for index,path in enumerate(parts):
        url=f'https://raw.githubusercontent.com/{slug}/{sha}/{path}'
        raw=get(url)
        if len(raw)>600000:raise RuntimeError('notice too long')
        raw.decode('utf-8')
        fn=f'{index:02d}-{Path(path).name}'
        (dst/fn).write_bytes(raw)
        records.append(f'{fn} | {url}')
    (dst/'PROVENANCE.txt').write_text(f'{name} {version} | Declared license: {p["license"]}\n'+'\n'.join(records)+'\n',encoding='utf-8')
    return ident, len(records)
todo=[p for i,p in pkgs.items() if i in seen and p['source'] and missing(p)]
errors=[]
with ThreadPoolExecutor(max_workers=10) as pool:
    futures={pool.submit(process,p):p for p in todo}
    for f,p in futures.items():
        try:print(*f.result())
        except Exception as e:errors.append(f'{p["name"]} {p["version"]}: {e}')
for e in errors:print(e)
if errors:raise SystemExit(1)
print(f'Retrieved upstream notices for {len(todo)} packages.')
