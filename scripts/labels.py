"""Rebuild the seven fixed HUD images. Not needed to compile or run Pulse."""
from pathlib import Path
import subprocess
from PIL import Image, ImageDraw, ImageFont

names = ["热点", "显存温度", "显存", "内存", "前部", "底部", "后顶"]
path, index = subprocess.check_output(["fc-match", "-f", "%{file}\n%{index}",
                                       "Noto Sans CJK SC:style=Medium"], text=True).splitlines()
font = ImageFont.truetype(path, 64, index=int(index))
if font.getname() != ("Noto Sans CJK SC", "Medium"):
    raise SystemExit("Expected Noto Sans CJK SC Medium")
data = bytearray()
for name in names:
    image = Image.new("L", (64 * len(name), 64))
    draw = ImageDraw.Draw(image)
    x0, y0, x1, y1 = draw.textbbox((0, 0), name, font=font)
    assert x1-x0 <= image.width and y1-y0 <= image.height
    draw.text(((image.width-x0-x1)//2, (64-y0-y1)//2), name, font=font, fill=255)
    data.extend(image.tobytes())
target = Path(__file__).resolve().parents[1] / "src" / "labels.alpha"
target.write_bytes(data)
