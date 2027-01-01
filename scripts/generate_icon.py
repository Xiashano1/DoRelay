"""Generate original DoRelay brand assets. Dev-only: Python + Pillow + numpy.
No external image sources, runtime dependencies or network calls.
"""
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "crates/desktop/assets"
OUT = ROOT / "test-out/icon-v0.4.4"
SVG = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">
  <title>DoRelay task relay mark</title>
  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2="1" y2="1">
      <stop stop-color="#6573ce"/>
      <stop offset=".52" stop-color="#4c4f9a"/>
      <stop offset="1" stop-color="#30345f"/>
    </linearGradient>
    <linearGradient id="back" x1="0" y1="0" x2="1" y2="1">
      <stop stop-color="#c1d2ff"/>
      <stop offset="1" stop-color="#8998eb"/>
    </linearGradient>
    <linearGradient id="front" x1="0" y1="0" x2="1" y2="1">
      <stop stop-color="#ffffff"/>
      <stop offset="1" stop-color="#e0e5ff"/>
    </linearGradient>
  </defs>
  <rect x="6" y="6" width="244" height="244" rx="57" fill="url(#tile)"/>
  <rect x="7.5" y="7.5" width="241" height="241" rx="55.5" fill="none" stroke="#d2dcff" stroke-opacity=".36" stroke-width="3"/>
  <!-- Two offset task cards: queued work is passed to the front, checked card. -->
  <rect x="97" y="50" width="105" height="120" rx="24" fill="#262b58" opacity=".42"/>
  <rect x="97" y="45" width="105" height="120" rx="24" fill="url(#back)"/>
  <path d="M121 68h54" stroke="#4b57a1" stroke-opacity=".53" stroke-width="9" stroke-linecap="round"/>
  <rect x="51" y="87" width="131" height="130" rx="27" fill="#252750" opacity=".38"/>
  <rect x="51" y="82" width="131" height="130" rx="27" fill="url(#front)"/>
  <path d="m80 145 24 24 50-52" fill="none" stroke="#5159a9" stroke-width="17" stroke-linecap="round" stroke-linejoin="round"/>
</svg>
"""
S = 4
N = 256*S
def xy(v):
    return round(v*S)
def rect_values(x,y,w,h):
    return tuple(map(xy,(x,y,x+w,y+h)))
def color(code):
    return tuple(bytes.fromhex(code.strip("#")))

def render_master():
    master=Image.new("RGBA",(N,N))
    def gradient(bounds,stops):
        x,y,w,h=bounds
        aa=np.linspace(0, N/S,N,dtype=np.float32)
        t=np.clip(((aa[None,:]-x)/w+(aa[:,None]-y)/h)*.5,0,1)
        rgb=np.stack([np.interp(t,[v for v,_ in stops],[color(c)[i] for _,c in stops]) for i in range(3)], axis=-1).astype(np.uint8)
        return Image.fromarray(rgb,"RGB").convert("RGBA")
    def rounded(x,y,w,h,r,fill,opacity=1,outline_width=0):
        mask=Image.new("L",(N,N));d=ImageDraw.Draw(mask)
        bounds=rect_values(x,y,w,h)
        if outline_width:
            d.rounded_rectangle(bounds,radius=xy(r),outline=round(255*opacity),width=xy(outline_width))
        else:
            d.rounded_rectangle(bounds,radius=xy(r),fill=round(255*opacity))
        layer=gradient((x,y,w,h),fill) if isinstance(fill,list) else Image.new("RGBA",(N,N),(*color(fill),255))
        layer.putalpha(mask);master.alpha_composite(layer)
    def stroke(points,width,fill,opacity=1):
        mask=Image.new("L",(N,N));d=ImageDraw.Draw(mask)
        pts=[(xy(x),xy(y)) for x,y in points];val=round(255*opacity)
        d.line(pts,fill=val,width=xy(width),joint="curve")
        r=xy(width/2)
        for x,y in pts:
            d.ellipse((x-r,y-r,x+r,y+r),fill=val)
        layer=Image.new("RGBA",(N,N),(*color(fill),255));layer.putalpha(mask)
        master.alpha_composite(layer)
    rounded(6,6,244,244,57,[(0,"6573ce"),(.52,"4c4f9a"),(1,"30345f")])
    rounded(7.5,7.5,241,241,55.5,"d2dcff",.36,outline_width=3)
    rounded(97,50,105,120,24,"262b58",.42)
    rounded(97,45,105,120,24,[(0,"c1d2ff"),(1,"8998eb")])
    stroke([(121,68),(175,68)],9,"4b57a1",.53)
    rounded(51,87,131,130,27,"252750",.38)
    rounded(51,82,131,130,27,[(0,"ffffff"),(1,"e0e5ff")])
    stroke([(80,145),(104,169),(154,117)],17,"5159a9")
    return master

def main():
    assert ASSETS.is_dir()
    OUT.mkdir(parents=True, exist_ok=True)
    (ASSETS/"dorelay.svg").write_text(SVG,encoding="utf8",newline="\n")
    master=render_master()
    sizes=[16,20,24,32,40,48,64,96,128,256]
    icons={px:master.resize((px,px),Image.Resampling.LANCZOS) for px in sizes}
    icons[256].save(ASSETS/"dorelay.png")
    (ASSETS/"dorelay-64.rgba").write_bytes(icons[64].tobytes())
    icons[256].save(ASSETS/"dorelay.ico",format="ICO",sizes=[(px,px) for px in sizes],append_images=[icons[px] for px in sizes if px!=256])
    canvas=Image.new("RGB",(780,604),"#f5f6f9")
    draw=ImageDraw.Draw(canvas)
    draw.text((20,12),"DoRelay task relay | actual scale / enlarged crop",fill="#25283a")
    for y,bg,fg in [(45,"#f6f7fa","#30334a"),(318,"#212432","#f2f4ff")]:
        draw.rounded_rectangle((12,y,768,y+264),radius=16,fill=bg,outline="#888b9c")
        draw.text((28,y+8),"Light" if y==45 else "Dark",fill=fg)
        x=29
        for px in [16,24,32,64,256]:
            ico=icons[px]
            draw.text((x,y+27),f"{px}px",fill=fg)
            if px<256:
                canvas.paste(ico,(x+40-px//2,y+51),ico)
                zoom=ico.resize((96,96),Image.Resampling.NEAREST)
                canvas.paste(zoom,(x,y+118),zoom)
                x+=118
            else:
                big=ico.resize((217,217),Image.Resampling.LANCZOS)
                canvas.paste(big,(x+16,y+39),big)
    canvas.save(OUT/"icon-preview.png")
    for px in [16,24,32,64,256]: icons[px].save(OUT/f"icon-{px}.png")
    with Image.open(ASSETS/"dorelay.ico") as im:
        actual=sorted(im.ico.sizes())
        assert actual==[(px,px) for px in sizes],actual
        print("ICO frames",actual)
        for px in sizes:
            fr=im.ico.getimage((px,px)).convert("RGBA")
            assert fr.tobytes()==icons[px].tobytes(),px
    assert len((ASSETS/"dorelay-64.rgba").read_bytes())==64*64*4
    print("RGBA", icons[64].size,"alpha extrema",icons[64].getchannel("A").getextrema())
    print("PNG",icons[256].size,"alpha extrema",icons[256].getchannel("A").getextrema())
if __name__=="__main__":
    main()
