"""Generate Windows MSI and ZIP packages from an explicit public-file allowlist.

The MSI is per-user, with a Start menu shortcut and Windows uninstall entry.
The package process never launches the user's actual application or reads its DB.
"""
from pathlib import Path
import argparse, hashlib, re, shutil, subprocess, tempfile, uuid, zipfile
import xml.etree.ElementTree as ET
root=Path(__file__).resolve().parents[1]
p=argparse.ArgumentParser()
p.add_argument('build',type=Path)
p.add_argument('wix',type=Path)
p.add_argument('--skip-msi-extraction',action='store_true',help='Only skip MSI administrative extraction if the environment disallows it')
opts=p.parse_args()
build=opts.build.resolve();wix=opts.wix.resolve()
assert root/'dist' in build.parents,'Build folder must be within dist/'
version=re.search(r'^version\s*=\s*"([^"]+)"',(root/'Cargo.toml').read_text('utf-8'),re.M)[1]
assert re.fullmatch(r'\d+\.\d+\.\d+',version)
prefix=f'DoRelay-v{version}'
out=root/'dist'/f'packages-v{version}'
work=root/'test-out'/f'installer-stage-v{version}'
if out.exists() or work.exists():raise SystemExit('Use fresh package directories; existing outputs are not overwritten.')
out.mkdir();work.mkdir(parents=True)
payload=work/'payload';payload.mkdir()
# No directory-wide copying from a developer profile; every shipped path is explicit.
files={'dorelay.exe':build/'dorelay.exe','dorelay-mcp.exe':build/'dorelay-mcp.exe',
       'THIRD_PARTY_NOTICES.txt':build/'THIRD_PARTY_NOTICES.txt'}
for name in ('README.md','README.zh-CN.md','MCP-QUICKSTART.md','LICENSE','LICENSE.md','THIRD_PARTY.md',
             'LICENSES/Apache-2.0.txt','LICENSES/GPL-3.0-only.txt',
             'docs/MCP.md','docs/MCP.zh-CN.md','docs/BUILD.md',
             'skills/dorelay-planner/SKILL.md'):
    files[name]=root/name
files[f'docs/RELEASE-v{version}.md']=root/f'docs/RELEASE-v{version}.md'
for name in ('settings','lists','habits','habits-zh','drawer-en','drawer-zh'):
    files[f'docs/images/{name}.png']=root/f'docs/images/{name}.png'
assert 'Unresolved notices: 0' in (build/'THIRD_PARTY_NOTICES.txt').read_text('utf-8'), 'Resolve missing dependency notices before packaging.'
for rel,source in files.items():
    if not source.is_file():raise FileNotFoundError(source)
    dst=payload/rel;dst.parent.mkdir(parents=True,exist_ok=True);shutil.copyfile(source,dst)
# Public binaries are built by CI, or audited before any local publication.
def digest(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def make_zip(dest,entry_names,folder):
    with zipfile.ZipFile(dest,'w',compression=zipfile.ZIP_DEFLATED,compresslevel=9) as z:
        for rel in sorted(entry_names):
            z.write(payload/rel,f'{folder}/{rel}')
    with zipfile.ZipFile(dest) as z:
        assert z.testzip() is None
        assert set(z.namelist())=={f'{folder}/{x}' for x in entry_names}
        for rel in entry_names:
            assert hashlib.sha256(z.read(f'{folder}/{rel}')).hexdigest()==digest(payload/rel)
full=out/f'{prefix}-windows-x64-portable.zip'
make_zip(full,files.keys(),f'{prefix}-windows-x64')
mcp=out/f'{prefix}-mcp-windows-x64.zip'
mcp_files=['dorelay-mcp.exe','MCP-QUICKSTART.md','LICENSE','LICENSE.md','THIRD_PARTY.md','THIRD_PARTY_NOTICES.txt',
           'LICENSES/Apache-2.0.txt','LICENSES/GPL-3.0-only.txt','docs/MCP.md','docs/MCP.zh-CN.md',
           'skills/dorelay-planner/SKILL.md']
make_zip(mcp,mcp_files,f'{prefix}-mcp-windows-x64')

# Per-user 64-bit MSI: separate program and user database directories.
ns='http://schemas.microsoft.com/wix/2006/wi';ET.register_namespace('',ns)
def elem(parent,tag,**attr):return ET.SubElement(parent,f'{{{ns}}}{tag}',attr)
def guid(name):return str(uuid.uuid5(uuid.NAMESPACE_URL,'https://github.com/Xiashano1/DoRelay/msi/'+name)).upper()
def stable_id(prefix,name):return prefix+hashlib.sha256(name.encode()).hexdigest()[:20]
doc=ET.Element(f'{{{ns}}}Wix')
product=elem(doc,'Product',Id='*',Name='DoRelay',Language='2052',Codepage='936',Version=version,Manufacturer='DoRelay contributors',UpgradeCode=guid('upgrade'))
elem(product,'Package',InstallerVersion='500',Compressed='yes',InstallScope='perUser',InstallPrivileges='limited',SummaryCodepage='936',Description='DoRelay native desktop planner and MCP server')
elem(product,'MajorUpgrade',Schedule='afterInstallInitialize',DowngradeErrorMessage='已安装更高版本的 DoRelay。')
elem(product,'MediaTemplate',EmbedCab='yes')
elem(product,'Property',Id='ARPURLINFOABOUT',Value='https://github.com/Xiashano1/DoRelay')
elem(product,'Property',Id='ARPHELPLINK',Value='https://github.com/Xiashano1/DoRelay/issues')
condition=elem(product,'Condition',Message='DoRelay requires 64-bit Windows.');condition.text='Installed OR VersionNT64'
td=elem(product,'Directory',Id='TARGETDIR',Name='SourceDir')
local=elem(td,'Directory',Id='LocalAppDataFolder');programs=elem(local,'Directory',Id='UserPrograms',Name='Programs')
install=elem(programs,'Directory',Id='INSTALLFOLDER',Name='DoRelay')
menu=elem(elem(td,'Directory',Id='ProgramMenuFolder'),'Directory',Id='AppMenu',Name='DoRelay')
dirs={'':install};components=[];cleanup=set()
def directory(rel):
    if rel in dirs:return dirs[rel]
    path=Path(rel);parent=str(path.parent).replace('\\','/')
    if parent=='.':parent=''
    node=elem(directory(parent),'Directory',Id=stable_id('D',rel),Name=path.name)
    dirs[rel]=node
    return node
for rel in sorted(files):
    parent=str(Path(rel).parent).replace('\\','/')
    if parent=='.':parent=''
    d=directory(parent);cid=stable_id('C',rel);components.append(cid)
    c=elem(d,'Component',Id=cid,Guid=guid(rel),Win64='yes')
    elem(c,'File',Id=stable_id('F',rel),Name=Path(rel).name,Source=str(payload/rel))
    # MSI ICE38: per-user component keypaths must use HKCU keys.
    elem(c,'RegistryValue',Root='HKCU',Key='Software\\DoRelay\\Installer',Name=cid,Type='integer',Value='1',KeyPath='yes')
    if parent not in cleanup:
        elem(c,'RemoveFolder',Id=stable_id('R',parent),On='uninstall')
        cleanup.add(parent)
c=elem(menu,'Component',Id='AppShortcut',Guid=guid('start-menu'),Win64='yes')
elem(c,'Shortcut',Id='StartDoRelay',Name='DoRelay',Description='DoRelay desktop planner',Target='[INSTALLFOLDER]dorelay.exe',WorkingDirectory='INSTALLFOLDER')
elem(c,'RemoveFolder',Id='RemoveMenu',On='uninstall')
# Preserve other programs: MSI removes these directories only when empty.
# ICE64 also requires parent directories without direct file components.
elem(c,'RemoveFolder',Id='RemoveUserProgramsIfEmpty',Directory='UserPrograms',On='uninstall')
for rel,d in dirs.items():
    if rel not in cleanup:
        elem(c,'RemoveFolder',Id=stable_id('R',rel),Directory=d.attrib['Id'],On='uninstall')

elem(c,'RegistryValue',Root='HKCU',Key='Software\\DoRelay\\Installer',Name='StartMenu',Type='integer',Value='1',KeyPath='yes')
components.append('AppShortcut')
feature=elem(product,'Feature',Id='MainFeature',Title='DoRelay',Level='1')
for cid in components:elem(feature,'ComponentRef',Id=cid)
# Use a regular MSI user interface with the GPL license displayed.
from installer_wizard import configure
configure(product, elem, guid, install, td, feature, c, payload/'dorelay.exe')
license_rtf=work/'license.rtf'
lic=(root/'LICENSES/GPL-3.0-only.txt').read_text('utf-8')
lic=lic.replace('\\','\\\\').replace('{','\\{').replace('}','\\}').replace('\n','\\par\n')
license_rtf.write_text(r'{\rtf1\ansi\deff0{\fonttbl{\f0 Segoe UI;}}\fs18 '+lic+'}',encoding='ascii',errors='backslashreplace')
elem(product,'WixVariable',Id='WixUILicenseRtf',Value=str(license_rtf))
wxs=work/'DoRelay.wxs';ET.indent(doc);ET.ElementTree(doc).write(wxs,encoding='utf-8',xml_declaration=True)
obj=work/'DoRelay.wixobj';installer=out/f'{prefix}-windows-x64.msi'
def run(args):subprocess.run([str(x) for x in args],check=True,cwd=root)
run([wix/'candle.exe','-nologo','-arch','x64','-out',obj,wxs])
# Native MSI wizard and WiX path validation; no application launch or downloads.
run([wix/'light.exe','-nologo','-cultures:zh-CN','-ext',wix/'WixUIExtension.dll','-pdbout',work/'DoRelay.wixpdb','-out',installer,obj])
# Verify MSI payload via administrative extraction, not by installing it on a developer's computer.
if not opts.skip_msi_extraction:
    dest=work/'msi-extracted';dest.mkdir()
    log=work/'msi-extract.log'
    subprocess.run(['msiexec.exe','/a',str(installer),'/qn',f'TARGETDIR={dest}','/l*v',str(log)],check=True)
    extracted=[x for x in dest.rglob('dorelay.exe') if x.is_file()]
    assert len(extracted)==1,extracted
    base=extracted[0].parent
    for rel in files:
        assert (base/rel).is_file(),rel
        assert digest(base/rel)==digest(payload/rel),rel
    print('PASS: MSI extracted file digests match the tested payload.')
else:
    print('MSI extraction was explicitly skipped; CI must verify install/extraction before release.')
assets=[installer,full,mcp]
(out/'SHA256SUMS.txt').write_text(''.join(f'{digest(a)}  {a.name}\n' for a in sorted(assets)),encoding='utf-8')
for a in assets:print(a.name, f'{a.stat().st_size/1048576:.2f} MiB')
print('PASS: ZIP integrity and exact allowlist verified; packages in',out)
