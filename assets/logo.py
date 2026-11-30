"""Genera el logo: un cubo de caras translúcidas con los vértices brillantes.

    python assets/logo.py

Escribe spacedd.ico, spacedd.png y spacedd.res (el icono que enlaza build.rs).
Solo hace falta para cambiar el dibujo: los tres archivos van en el repositorio.
"""
import io
import math
import struct
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

HERE = Path(__file__).resolve().parent
BLUE = (90, 162, 255)  # El acento de la interfaz (src/theme.rs).
CORE = (232, 242, 255)
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
SCALE = 4  # Se dibuja más grande y se reduce, para suavizar los bordes.

# Giro que deja ver los ocho vértices sin que se tapen.
YAW, PITCH = math.radians(38), math.radians(28)


def project(x, y, z):
    x, z = x * math.cos(YAW) + z * math.sin(YAW), -x * math.sin(YAW) + z * math.cos(YAW)
    y, z = y * math.cos(PITCH) - z * math.sin(PITCH), y * math.sin(PITCH) + z * math.cos(PITCH)
    return x, -y, z  # En pantalla, «y» crece hacia abajo; «z» positivo mira al que observa.


CORNERS = [(x, y, z) for x in (-1, 1) for y in (-1, 1) for z in (-1, 1)]
# (esquinas en orden, normal)
FACES = []
for axis in range(3):
    for side in (-1, 1):
        a, b = [i for i in range(3) if i != axis]
        ring = []
        for u, v in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
            point = [0, 0, 0]
            point[axis], point[a], point[b] = side, u, v
            ring.append(CORNERS.index(tuple(point)))
        normal = [0, 0, 0]
        normal[axis] = side
        FACES.append((ring, tuple(normal)))


def render(size):
    side = size * SCALE
    # En pequeño: trazos y puntos proporcionalmente más gruesos, o desaparecen.
    small = max(0.0, min(1.0, (64 - size) / 48))
    points = [project(*c) for c in CORNERS]
    reach = max(max(abs(p[0]), abs(p[1])) for p in points)
    margin = side * (0.15 - 0.05 * small)
    unit = (side / 2 - margin) / reach
    at = [(side / 2 + p[0] * unit, side / 2 + p[1] * unit) for p in points]
    depth = [p[2] for p in points]

    image = Image.new("RGBA", (side, side), (0, 0, 0, 0))

    def layer(draw):
        nonlocal image
        top = Image.new("RGBA", image.size, (0, 0, 0, 0))
        draw(ImageDraw.Draw(top))
        image = Image.alpha_composite(image, top)

    faces = sorted(FACES, key=lambda f: sum(depth[i] for i in f[0]))
    edge = side * (0.016 + 0.026 * small)
    for ring, normal in faces:
        nx, ny, nz = project(*normal)
        front = nz > 0
        # Luz desde arriba a la izquierda: distingue las caras entre sí.
        light = max(0.0, -0.35 * nx - 0.75 * ny + 0.55 * nz)
        shade = 0.7 + 0.55 * min(1.0, light)
        tone = tuple(min(255, int(c * shade + 40 * max(0.0, shade - 1.0))) for c in BLUE)
        alpha = int((128 if front else 60) + 70 * small)
        layer(lambda d: d.polygon([at[i] for i in ring], fill=tone + (alpha,)))
        if not front and size >= 32:
            layer(lambda d: d.line([at[i] for i in ring + ring[:1]], fill=BLUE + (80,), width=max(1, int(edge * 0.55)), joint="curve"))
    for ring, normal in faces:
        if project(*normal)[2] > 0:
            layer(lambda d: d.line([at[i] for i in ring + ring[:1]], fill=(150, 198, 255, 225), width=max(1, int(edge)), joint="curve"))

    # Vértices: halo difuminado y un núcleo casi blanco. Los de atrás, más tenues.
    order = sorted(range(8), key=lambda i: depth[i])
    hidden = order[0]
    radius = side * (0.030 + 0.022 * small)
    # Solo se difumina la transparencia: difuminar el color lo oscurecería.
    mask = Image.new("L", image.size, 0)
    draw = ImageDraw.Draw(mask)
    for i in order:
        if i == hidden and size < 32:
            continue
        x, y = at[i]
        r = radius * (1.9 if i != hidden else 1.2)
        draw.ellipse((x - r, y - r, x + r, y + r), fill=255 if i != hidden else 140)
    mask = mask.filter(ImageFilter.GaussianBlur(radius * 1.1))
    halo = Image.new("RGBA", image.size, BLUE + (0,))
    halo.putalpha(mask)
    image = Image.alpha_composite(image, halo)
    image = Image.alpha_composite(image, halo)

    def cores(d):
        for i in order:
            if i == hidden and size < 32:
                continue
            x, y = at[i]
            r = radius * (0.95 if i != hidden else 0.6)
            d.ellipse((x - r, y - r, x + r, y + r), fill=CORE + (255 if i != hidden else 170,))

    layer(cores)
    # Con el color premultiplicado, los bordes no se ensucian al reducir.
    return image.convert("RGBa").resize((size, size), Image.LANCZOS).convert("RGBA")


def entry(image):
    """Imagen en el formato de un icono: PNG la grande, mapa de bits las demás."""
    size = image.width
    if size >= 256:
        data = io.BytesIO()
        image.save(data, "PNG")
        return data.getvalue()
    # Cabecera con el doble de alto (color y máscara), filas de abajo arriba.
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, size * size * 4, 0, 0, 0, 0)
    pixels = image.transpose(Image.FLIP_TOP_BOTTOM).tobytes("raw", "BGRA")
    mask = bytes(((size + 31) // 32) * 4 * size)
    return header + pixels + mask


def write_ico(path, images):
    out = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    for size, data in images:
        out += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    path.write_bytes(out + b"".join(data for _, data in images))


def resource(kind, name, data):
    """Una entrada de un archivo .res, con tipo y nombre numéricos."""
    header = struct.pack("<IIHHHHIHHII", len(data), 32, 0xFFFF, kind, 0xFFFF, name, 0, 0x1030, 0, 0, 0)
    return header + data + bytes(-len(data) % 4)


def write_res(path, images):
    # Empieza con una entrada vacía que identifica el formato.
    out = resource(0, 0, b"")
    group = struct.pack("<HHH", 0, 1, len(images))
    for number, (size, data) in enumerate(images, 1):
        out += resource(3, number, data)  # RT_ICON
        group += struct.pack("<BBBBHHIH", size % 256, size % 256, 0, 0, 1, 32, len(data), number)
    out += resource(14, 1, group)  # RT_GROUP_ICON: el icono número 1 del programa.
    path.write_bytes(out)


if __name__ == "__main__":
    rendered = {size: render(size) for size in SIZES}
    images = [(size, entry(rendered[size])) for size in SIZES]
    write_ico(HERE / "spacedd.ico", images)
    write_res(HERE / "spacedd.res", images)
    render(512).save(HERE / "spacedd.png")
    assert Image.open(HERE / "spacedd.ico").info["sizes"] == {(s, s) for s in SIZES}
    print("listo:", ", ".join(map(str, SIZES)))
