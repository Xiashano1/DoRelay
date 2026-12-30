"""Local QA only: render seeded demo tasks (no personal task database is touched)."""
import pathlib, subprocess, sys
from PIL import Image
root=pathlib.Path(__file__).resolve().parents[1]
out=root/"test-out";out.mkdir(exist_ok=True)
exe=pathlib.Path(sys.argv[1]) if len(sys.argv)>1 else root/"dist/v0.1.0/dorelay.exe"
ppm=out/"preview.ppm"
subprocess.run([str(exe),"--preview",str(ppm)],check=True,timeout=25)
im=Image.open(ppm);im.save(out/"preview.png");print(im.size, out/"preview.png")
