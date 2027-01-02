"""Regenerate the bundled installer artwork with Pillow. Run from the repository root.

One storyboard serves every system: the logo comes together, files rise over the hills, and at the end they move
in. Windows draws it from sprites.bmp and scene.nsh, Linux from the layers and setup.css, and a Mac shows a still.
"""
import re
import struct
from math import sin
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont, ImageOps

shell = Path('apps/desktop/src-tauri')
out = shell / 'artwork'
setup = out / 'setup'
setup.mkdir(parents=True, exist_ok=True)
pictures = Path('apps/desktop/src/assets/system-care')
# Everything is drawn at four times its size on the screen. The results keep twice, for sharp displays.
scale = 4
keep = 2
INK, FOREST, MINT, AMBER = '#1b263b', '#0d5c36', '#4ed98a', '#f09a00'


def blank(w, h):
    return Image.new('RGBA', (w * scale, h * scale))


def rgb(color):
    return tuple(int(color[i:i + 2], 16) for i in (1, 3, 5))


def fade(w, h, top, bottom):
    column = Image.new('RGB', (1, h))
    for y in range(h):
        t = y / max(1, h - 1)
        column.putpixel((0, y), tuple(round(a + t * (b - a)) for a, b in zip(rgb(top), rgb(bottom))))
    return column.resize((w, h)).convert('RGBA')


def glow(image, x, y, radius, color, strength):
    mask = Image.new('L', image.size)
    ImageDraw.Draw(mask).ellipse([v * scale for v in (x - radius, y - radius, x + radius, y + radius)], fill=strength)
    mask = mask.filter(ImageFilter.GaussianBlur(radius * scale * .45))
    light = Image.new('RGBA', image.size, color)
    light.putalpha(mask)
    image.alpha_composite(light)


def sky(w, h):
    image = fade(w * scale, h * scale, '#fbfbf3', '#c3e8d6')
    glow(image, w * .5, h * .3, min(w, h) * .55, '#ffffff', 200)
    return image


def hill(w, h, top, wave, shift, colors):
    """One ridge with a light edge, on a transparent ground."""
    def ridge(x):
        t = x / (w * scale)
        return scale * (top + wave * sin(4.4 * t + shift) + wave * .25 * sin(11 * t + shift))
    mask = Image.new('L', (w * scale, h * scale))
    points = [(x, ridge(x)) for x in range(w * scale)]
    ImageDraw.Draw(mask).polygon(points + [(w * scale, h * scale), (0, h * scale)], fill=255)
    image = blank(w, h)
    start = max(0, int((top - 1.3 * wave) * scale))
    image.paste(fade(w * scale, h * scale - start, *colors), (0, start))
    light = ImageChops.subtract(mask, ImageChops.offset(mask, 0, round(1.2 * scale))).point(lambda v: v // 4)
    image.paste(Image.new('RGBA', image.size, 'white'), (0, 0), light)
    image.putalpha(mask)
    return image


def sun(w, h, x, y, r):
    image = blank(w, h)
    glow(image, x, y, r * 1.9, '#ffcf70', 110)
    ImageDraw.Draw(image).ellipse([v * scale for v in (x - r, y - r, x + r, y + r)], '#ffd27d')
    return image


def outline(path):
    """The points of an SVG path that uses the absolute commands of app.svg."""
    points, at, command = [], (0, 0), ''
    tokens = re.findall(r'[A-Z]|-?[\d.]+', path)

    def number():
        return float(tokens.pop(0))

    while tokens:
        if tokens[0].isalpha():
            command = tokens.pop(0)
        if command == 'Z':
            continue
        if command == 'H':
            at = (number(), at[1])
        elif command == 'V':
            at = (at[0], number())
        elif command in 'ML':
            at = (number(), number())
        elif command in 'QCA':
            if command == 'A':
                for _ in range(5):
                    number()
                end = (number(), number())
                # The only arcs are the rounded corner at the lower left.
                corner = (min(at[0], end[0]), max(at[1], end[1]))
                controls = [tuple(a + .5523 * (c - a) for a, c in zip(p, corner)) for p in (at, end)]
            else:
                controls = [(number(), number()) for _ in range(1 if command == 'Q' else 2)]
                end = (number(), number())
            bezier = [at, *controls, end]
            for i in range(1, 33):
                line = bezier
                while len(line) > 1:
                    line = [tuple(a + i / 32 * (b - a) for a, b in zip(p, q)) for p, q in zip(line, line[1:])]
                points.append(line[0])
            at = end
            continue
        else:
            raise ValueError(f'Unknown path command: {command}')
        points.append(at)
    return points


def logo_pieces(w, h, x, y, size):
    """The four parts of the logo around (x, y), each on its own layer with a soft shadow."""
    paths = re.findall(r'<path fill="([^"]+)"(?: opacity="([^"]+)")? d="([^"]+)"', (shell / 'icons/app.svg').read_text())
    pieces = []
    for group in ((0, 2), (1, 3), (4, 5), (6, 7)):
        image = blank(w, h)
        for i in group:
            fill, opacity, path = paths[i]
            points = [(scale * (x + (px - 667) * size / 944), scale * (y + (py - 640) * size / 944)) for px, py in outline(path)]
            mask = Image.new('L', image.size)
            ImageDraw.Draw(mask).polygon(points, fill=round(255 * float(opacity or 1)))
            layer = Image.new('RGBA', image.size, fill)
            layer.putalpha(mask)
            image.alpha_composite(layer)
        pieces.append(shadowed(image, 3, 2.5, 60))
    return pieces


def shadowed(image, blur, drop, strength):
    mask = ImageChops.offset(image.getchannel('A'), 0, round(drop * scale)).filter(ImageFilter.GaussianBlur(blur * scale))
    below = Image.new('RGBA', image.size, '#123c2c')
    below.putalpha(mask.point(lambda v: v * strength // 255))
    below.alpha_composite(image)
    return below


def picture(w, h, name, x, y, size, turn=0):
    art = Image.open(pictures / f'{name}.webp').convert('RGBA')
    art = art.crop(art.getbbox()).rotate(turn, Image.Resampling.BICUBIC, expand=True)
    art = ImageOps.contain(art, (size * scale, size * scale), Image.Resampling.LANCZOS)
    image = blank(w, h)
    image.alpha_composite(art, (round(x * scale - art.width / 2), round(y * scale - art.height / 2)))
    return shadowed(image, 3, 3, 70)


def tick(w, h, x, y, r):
    image = blank(w, h)
    draw = ImageDraw.Draw(image)
    for radius, color in ((r, 'white'), (r - 2.5, FOREST)):
        draw.ellipse([v * scale for v in (x - radius, y - radius, x + radius, y + radius)], color)
    stroke(draw, [(x - .38 * r, y + .02 * r), (x - .1 * r, y + .3 * r), (x + .4 * r, y - .28 * r)], .2 * r, 'white')
    return shadowed(image, 2.5, 2, 90)


def stroke(draw, points, width, color):
    points = [(a * scale, b * scale) for a, b in points]
    draw.line(points, color, round(width * scale), joint='curve')
    for a, b in points:
        r = width * scale / 2
        draw.ellipse((a - r, b - r, a + r, b + r), color)


def label(image, x, y, text, size, style, color):
    font = ImageFont.truetype(f'assets/fonts/Liberation{style}.ttf', size * scale)
    ImageDraw.Draw(image).text((x * scale, y * scale), text, color, font, anchor='mm')


def smaller(image, by=keep):
    return image.resize((image.width * by // scale, image.height * by // scale), Image.Resampling.LANCZOS)


# The Mac window. The Finder puts both icons on the two tiles and writes their names below them.
def mac():
    w, h = 660, 400
    image = sky(w, h)
    image.alpha_composite(sun(w, h, 330, 314, 40))
    image.alpha_composite(hill(w, h, 323, 10, 2.2, ('#b4dcc8', '#8cc6aa')))
    image.alpha_composite(picture(w, h, 'document', 284, 313, 54, 8))
    image.alpha_composite(picture(w, h, 'video', 377, 316, 52, -6))
    image.alpha_composite(picture(w, h, 'photo', 330, 307, 64))
    image.alpha_composite(hill(w, h, 342, 8, .4, ('#5fae8e', '#2f8468')))
    image.alpha_composite(hill(w, h, 361, 7, 3.4, ('#1f7355', FOREST)))
    for x in (170, 490):
        tile = blank(w, h)
        box = [v * scale for v in (x - 84, 118, x + 84, 302)]
        ImageDraw.Draw(tile).rounded_rectangle(box, 26 * scale, '#ffffff')
        soft = shadowed(tile, 9, 6, 46)
        # The tile itself lets the landscape through. Its shadow stays outside.
        soft.putalpha(ImageChops.subtract(soft.getchannel('A'), tile.getchannel('A').point(lambda v: v * 70 // 255)))
        image.alpha_composite(soft)
        ImageDraw.Draw(image).rounded_rectangle(box, 26 * scale, outline='#ffffff', width=scale)
    label(image, 330, 46, 'Drag QuireHut to Applications', 27, 'Sans-Bold', INK)
    label(image, 330, 78, 'One free app for everyday files', 15, 'Sans-Regular', '#3d5a4e')
    # Three marks that grow stronger lead the eye from one icon to the other.
    for i, color in enumerate((MINT, '#2b9a63', FOREST)):
        mark = blank(w, h)
        x = 301 + 22 * i
        stroke(ImageDraw.Draw(mark), [(x, 183), (x + 14, 199), (x, 215)], 6, color)
        mark.putalpha(mark.getchannel('A').point(lambda v, i=i: v * (55 + 22 * i) // 100))
        image.alpha_composite(mark)
    # Twice the pixels at 144 dots per inch is a sharp picture of the same size in the Finder.
    smaller(image).convert('RGB').save(out / 'dmg.png', dpi=(144, 144), optimize=True)


# The side panel of the wizards. Each layer: name, picture, and its moves as
# (start, length, sideways, down) in milliseconds and points: where it comes from, and where it goes at the end.
W, H = 164, 314
HUT = 82, 92


def panel():
    back = sky(W, H)
    name = blank(W, H)
    label(name, 82, 162, 'QuireHut', 23, 'Sans-Bold', INK)
    left, right, base, ribbon = logo_pieces(W, H, *HUT, 92)
    files = [('document', 38, 222, 44, 8), ('video', 127, 224, 42, -6), ('photo', 82, 215, 50, 0)]
    rise = [(name, picture(W, H, name, x, y, size, turn), (900 + 140 * i, 900, 0, 84),
             (150 + 130 * i, 750, HUT[0] - x, HUT[1] + 14 - y)) for i, (name, x, y, size, turn) in enumerate(files)]
    layers = [
        ('sun', sun(W, H, 116, 216, 22), (0, 1500, 0, 46), None),
        ('far', hill(W, H, 240, 9, 2.2, ('#b4dcc8', '#8cc6aa')), None, None),
        *rise,
        ('near', hill(W, H, 262, 8, .4, ('#5fae8e', '#2f8468')), None, None),
        ('front', hill(W, H, 289, 8, 3.4, ('#1f7355', FOREST)), None, None),
        ('name', name, None, None),
        ('roof-dark', left, (150, 750, -62, -44), None),
        ('roof-light', right, (260, 750, 62, -44), None),
        ('base', base, (370, 750, -62, 52), None),
        ('ribbon', ribbon, (480, 750, 66, 60), None),
    ]
    done = ('done', tick(W, H, 116, 126, 15), None, (1150, 450, 0, 16))
    return back, layers, done


def bitmap(image, name):
    """A 32-bit bitmap with its colours multiplied by alpha, as Windows blends it."""
    r, g, b, a = image.split()
    pixels = Image.merge('RGBA', [ImageChops.multiply(c, a) for c in (b, g, r)] + [a])
    data = pixels.transpose(Image.Transpose.FLIP_TOP_BOTTOM).tobytes()
    (out / name).write_bytes(struct.pack('<2sIHHI', b'BM', 54 + len(data), 0, 0, 54) + struct.pack(
        '<IiiHHIIiiII', 40, image.width, image.height, 1, 32, 0, len(data), 2835, 2835, 0, 0) + data)


def windows(back, layers, done):
    smaller(back).convert('RGB').save(out / 'back.bmp')
    sprites, rows, top = [], {'WELCOME': [], 'FINISH': []}, 0
    for name, layer, enter, leave in [*layers, done]:
        image = smaller(layer)
        x, y, right, bottom = image.getbbox()
        sprites.append((image.crop((x, y, right, bottom)), top))
        place = f'{x} {y} {right - x} {bottom - y} {top}'
        top += bottom - y
        for page, move, way in (('WELCOME', enter, 'in'), ('FINISH', leave, 'in' if name == 'done' else 'out')):
            if name == 'done' and page == 'WELCOME':
                continue
            start, length, dx, dy = move or (0, 0, 0, 0)
            rows[page].append(f'  !insertmacro QUIREHUT_SPRITE {place} {start} {length} {dx * keep} {dy * keep} {way if move else "still"}')
    sheet = Image.new('RGBA', (max(s.width for s, _ in sprites), top))
    for sprite, at in sprites:
        sheet.paste(sprite, (0, at))
    bitmap(sheet, 'sprites.bmp')
    text = ['; Written by scripts/installer-art.py. Each line: place, size, row in sprites.bmp, start, length, way and kind.']
    for page, lines in rows.items():
        text += [f'!macro QUIREHUT_SCENE_{page}', *lines, '!macroend']
    (out / 'scene.nsh').write_text('\n'.join(text) + '\n')
    # Shown until the first frame, and when the animation cannot run.
    still = back.copy()
    for _, layer, _, _ in layers:
        still.alpha_composite(layer)
    smaller(still, 1).convert('RGB').save(out / 'sidebar.bmp')
    header = Image.new('RGBA', (150 * scale, 57 * scale), 'white')
    for piece in logo_pieces(150, 57, 119, 28, 44):
        header.alpha_composite(piece)
    smaller(header, 1).convert('RGB').save(out / 'header.bmp')


def linux(back, layers, done):
    """GTK draws the same layers from a style sheet, which also follows the system's choice of less motion."""
    zoom = 1.3
    width, height = round(W * zoom), round(H * zoom)
    rules = ['/* Written by scripts/installer-art.py. */',
             f'.scene {{ min-width: {width}px; min-height: {height}px; background-size: {width}px {height}px; '
             'background-repeat: no-repeat; }']
    frames = []
    for name, layer, enter, leave in [('back', back, None, None), *layers, done]:
        smaller(layer).save(setup / f'setup-{name}.png', optimize=True)
        rules.append(f'.scene.{name} {{ background-image: url("setup-{name}.png"); }}')
        if name == 'done':
            rules.append('.scene.done { opacity: 0; }')
        for page, move in (('welcome', enter), ('finish', leave)):
            if not move:
                continue
            start, length, dx, dy = move
            arrives = page == 'welcome' or name == 'done'

            def place(part, opacity):
                return f'{{ background-position: {round(dx * zoom * part)}px {round(dy * zoom * part)}px; opacity: {opacity}; }}'
            away, home = place(1, 0), place(0, 1)
            # Slightly too far before it settles. A curve that leaves its range would stop GTK from drawing.
            past = f' 70% {place(-.05, 1)}' if arrives else ''
            curve = 'ease-out' if arrives else 'ease-in-out'
            if page == 'finish':
                # Also the end of the scene for someone who turned animations off.
                rules.append(f'.finish .scene.{name} {{ opacity: {int(arrives)}; }}')
            rules.append(f'.{page} .scene.{name} {{ animation: {page}-{name} {length}ms {curve} {start}ms 1 both; }}')
            frames.append(f'@keyframes {page}-{name} {{ from {away if arrives else home}{past} to {home if arrives else away} }}')
    (setup / 'setup.css').write_text('\n'.join(rules + frames) + '\n')


mac()
scene = panel()
windows(*scene)
linux(*scene)
