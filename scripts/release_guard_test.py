"""Offline checks for release-guard failure paths; all fixtures are generated in memory or in Temp."""
import contextlib
import hashlib
import io
import json
import pathlib
import tempfile
import unittest
import zipfile
from unittest.mock import patch
import release_guard as guard


class GuardTests(unittest.TestCase):
    def test_names_and_credentials(self):
        for path in ("dist/app.exe","docs/../database.db","crates/desktop/secret.key","test-out/notes.txt","docs/images/me.png"):
            self.assertFalse(guard.source_ok(path))
        bad = ("gh"+"p_"+("x"*36)).encode()
        with self.assertRaisesRegex(SystemExit,"credential"):
            guard.privacy("fake.rs", bad)

    def test_compiler_literals_are_not_a_token_bypass(self):
        exe = "dorelay.exe"
        flag = b"task"+b"--preview-settings"+b"--preview-wide"+b"--preview-live"
        guard.privacy(exe, flag)
        secret = b"sk-" + b"abcd" * 12
        svg = b"mask-border-source" + b"sampleattribute" * 5
        with patch.object(guard, "public_svg_names", return_value=svg):
            guard.privacy(exe, svg)
            for name, value in (("source.rs",flag), (exe,flag+b"z"), (exe,b"ta"+secret),
                                (exe,flag+b" "+secret), (exe,svg+b"z"), (exe,secret.decode().encode("utf-16le"))):
                with self.assertRaisesRegex(SystemExit, "credential"):
                    guard.privacy(name, value)
        with patch.object(guard, "public_svg_names", return_value=b""):
            with self.assertRaisesRegex(SystemExit, "credential"):
                guard.privacy(exe, svg)

    def test_real_encodings_and_exact_nul_boundaries(self):
        exe = "dorelay.exe"
        public = guard.PUBLIC_FLAG_RUNS[1]
        secret = b"sk-" + b"abCD12_" * 7
        for encoding in ("ascii", "utf-16le", "utf-16be"):
            raw = ("test " + secret.decode()).encode(encoding)
            with self.assertRaisesRegex(SystemExit, "credential"):
                guard.privacy(exe, b"z" + raw)
        for raw in (public+b"x", public+bytes(1)+b"x"*17, secret[:23]+bytes(1)+secret[23:],
                    public+bytes(1)+b"xy"+b" noise "+secret, public+bytes(1)+b"xy "+public+b"xy"):
            with self.assertRaisesRegex(SystemExit,"credential"):
                guard.privacy(exe, raw)
        with contextlib.redirect_stdout(io.StringIO()):
            guard.privacy(exe, b"prefix "+public+bytes(3)+b"x"+bytes(1)+b"y.")
        self.assertIn(("UTF16BE",b"example"),list(guard.encoded_payloads("example".encode("utf-16be"))))

    def test_distribution(self):
        import base64
        import zipfile
        version="v0.6.0"; prefix="DoRelay-"+version
        png=base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO3z+QUAAAAASUVORK5CYII=")
        mcp={"dorelay-mcp.exe","MCP-QUICKSTART.md","skills/dorelay-planner/SKILL.md","docs/MCP.md","docs/MCP.zh-CN.md","LICENSE","LICENSE.md","LICENSES/GPL-3.0-only.txt","LICENSES/Apache-2.0.txt","THIRD_PARTY.md","THIRD_PARTY_NOTICES.txt"}
        docs={"dorelay.exe","README.md","README.zh-CN.md","docs/BUILD.md",f"docs/RELEASE-{version}.md"}
        docs |= {"docs/images/"+name+".png" for name in ("habits","habits-zh","settings","lists","drawer-en","drawer-zh")}
        with tempfile.TemporaryDirectory() as temp:
            out=pathlib.Path(temp)/("packages-"+version);out.mkdir()
            for foreign in (False,True):
                entries={}
                for package,folder,items in (("-windows-x64-portable.zip","-windows-x64",mcp|docs),("-mcp-windows-x64.zip","-mcp-windows-x64",mcp)):
                    asset=out/(prefix+package)
                    with zipfile.ZipFile(asset,"w") as z:
                        for s in items:
                            data=png if s.endswith(".png") else (b"Unresolved notices: 0" if s=="THIRD_PARTY_NOTICES.txt" else b"fixture")
                            z.writestr(prefix+folder+"/"+s,data)
                        if foreign:z.writestr(prefix+folder+"/README-extra.md",b"unexpected")
                    entries[asset.name]=hashlib.sha256(asset.read_bytes()).hexdigest()
                installer=out/(prefix+"-windows-x64.msi");installer.write_bytes(b"fixture")
                entries[installer.name]=hashlib.sha256(installer.read_bytes()).hexdigest()
                (out/"SHA256SUMS.txt").write_text("".join(v+"  "+k+"\n" for k,v in entries.items()),"utf8")
                if foreign:
                    with self.assertRaises(SystemExit):guard.packages(out, True)
                else:
                    with contextlib.redirect_stdout(io.StringIO()):guard.packages(out, True)

    def test_source_archive(self):
        blob=b"sample code\n"
        dep=b"sample dependency\n"; filehash=hashlib.sha256(dep).hexdigest()
        cratehash="e"*64
        lock=('[[package]]\nname = "sample"\nversion = "1.0.0"\nsource = "registry+fixture"\nchecksum = "'+cratehash+'"\n').encode()
        git_blobs={"111":blob,"222":lock}
        def fake_git(*a):
            if a[0]=="ls-tree":return b"100644 blob 111\tREADME.md\x00100644 blob 222\tCargo.lock\x00"
            return git_blobs[a[-1]]
        base={"README.md":blob,"Cargo.lock":lock,".cargo/config.toml":b'[source.crates-io]\nreplace-with="vendored-sources"\n[source.vendored-sources]\ndirectory="vendor"\n',
            "vendor/sample-1.0.0/src.rs":dep,
            "vendor/sample-1.0.0/.cargo-checksum.json":json.dumps({"package":cratehash,"files":{"src.rs":filehash}}).encode()}
        with tempfile.TemporaryDirectory() as temp, patch.object(guard,"git",fake_git):
            dest=pathlib.Path(temp)/"fixture.zip"
            for extra,reason in (({},None),({"unexpected.sqlite":b"fake"},"unexpected"),({"README.md":b"different"},"differs"),({"vendor/sample-1.0.0/src.rs":b"different"},"checksums")):
                with zipfile.ZipFile(dest,"w") as z:
                    for name,payload in (base|extra).items(): z.writestr("fixture/"+name,payload)
                if reason:
                    with self.assertRaisesRegex(SystemExit,reason):guard.source_archive(dest,"fixture")
                else:
                    with contextlib.redirect_stdout(io.StringIO()):guard.source_archive(dest,"fixture")


if __name__=="__main__":
    unittest.main()
