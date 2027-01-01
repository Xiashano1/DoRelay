"""Local QA only: render seeded demo tasks (no personal task database is touched)."""
from current_build import build_dir
import pathlib, subprocess, sys
from PIL import Image
root=pathlib.Path(__file__).resolve().parents[1]
out=root/"test-out";out.mkdir(exist_ok=True)
exe=pathlib.Path(sys.argv[1]) if len(sys.argv)>1 else build_dir(root)/"dorelay.exe"
ppm=out/"preview.ppm"
subprocess.run([str(exe),"--preview",str(ppm)],check=True,timeout=25)
im=Image.open(ppm);im.save(out/"preview.png");print(im.size, out/"preview.png")
