"""Membuat logo Live Chat Overlay -> assets/icon.png (256px) dan assets/icon.ico.

Jalankan ulang bila desain diubah:  python assets/make_icon.py
Butuh Pillow:  pip install pillow
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

OUT = Path(__file__).resolve().parent
S = 1024  # kanvas besar, nanti diperkecil agar tepinya halus


def vertical_gradient(size, top, bottom):
    img = Image.new("RGBA", (size, size))
    px = img.load()
    for y in range(size):
        t = y / (size - 1)
        c = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3)) + (255,)
        for x in range(size):
            px[x, y] = c
    return img


def render(detail: bool) -> Image.Image:
    # Latar: kotak membulat, gradasi ungu tua -> biru tua.
    bg = vertical_gradient(S, (88, 56, 214), (22, 20, 58))
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, S - 1, S - 1), radius=230, fill=255)
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    img.paste(bg, (0, 0), mask)

    # Bayangan lembut gelembung.
    shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    sd = ImageDraw.Draw(shadow)
    bubble = (150, 210, 874, 706)
    sd.rounded_rectangle((bubble[0], bubble[1] + 26, bubble[2], bubble[3] + 26), radius=120, fill=(0, 0, 0, 120))
    sd.polygon([(300, 700), (300, 880), (470, 700)], fill=(0, 0, 0, 120))
    shadow = shadow.filter(ImageFilter.GaussianBlur(26))
    img = Image.alpha_composite(img, shadow)

    d = ImageDraw.Draw(img)
    # Gelembung chat putih + ekor.
    d.rounded_rectangle(bubble, radius=120, fill=(255, 255, 255, 255))
    d.polygon([(290, 690), (290, 868), (478, 690)], fill=(255, 255, 255, 255))

    if detail:
        # Tiga baris komentar.
        lines = [(250, 320, 720), (250, 440, 800), (250, 560, 560)]
        for x0, y, x1 in lines:
            d.rounded_rectangle((x0, y - 34, x1, y + 34), radius=34, fill=(120, 96, 235, 255))
    else:
        # Versi kecil (<=32px): hanya dua batang tebal agar tetap terbaca.
        d.rounded_rectangle((250, 330, 774, 420), radius=45, fill=(120, 96, 235, 255))
        d.rounded_rectangle((250, 500, 620, 590), radius=45, fill=(120, 96, 235, 255))

    # Titik merah LIVE di pojok kanan atas, dengan cincin gelap agar menonjol.
    cx, cy, r = 770, 250, 150
    d.ellipse((cx - r - 34, cy - r - 34, cx + r + 34, cy + r + 34), fill=(30, 26, 76, 255))
    d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=(255, 59, 92, 255))
    d.ellipse((cx - 62, cy - 62, cx + 62, cy + 62), fill=(255, 255, 255, 255))
    return img


def main() -> None:
    big = render(detail=True)
    small = render(detail=False)

    big.resize((256, 256), Image.LANCZOS).save(OUT / "icon.png")

    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    frames = []
    for s in sizes:
        src = small if s <= 32 else big
        frames.append(src.resize((s, s), Image.LANCZOS))
    frames[-1].save(OUT / "icon.ico", format="ICO", sizes=[(s, s) for s in sizes], append_images=frames[:-1])

    # Pratinjau untuk pengecekan manual (tidak dipakai aplikasi).
    sheet = Image.new("RGBA", (256 + 20 + 128 + 20 + 48 + 20 + 32 + 20 + 16, 256), (240, 240, 240, 255))
    x = 0
    for s in (256, 128, 48, 32, 16):
        sheet.paste(frames[sizes.index(s)], (x, (256 - s) // 2), frames[sizes.index(s)])
        x += s + 20
    sheet.save(OUT / "preview.png")
    print("OK:", OUT / "icon.png", OUT / "icon.ico")


if __name__ == "__main__":
    main()
