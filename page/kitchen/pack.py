"""Turns the bakes into the page's images and `layout.js`.

    blender -b --python page/kitchen/pack.py -- OUT DEST

A picture keeps light x as (x / (x + s)) ^ (1 / 2.4), with an s of its own: most of its 256 steps go to
the dark, and nothing is ever too bright for it.
"""
import json
import os
import sys

import bpy
import numpy as np

LIGHTS = ("moon", "lamp", "fridge", "ring")
SMALL = ("lever", "water", "fuse", "knob")
DOOR_COLUMNS = 6
QUALITY = dict(moon=80, lamp=84, ring=74, fridge=70, match=62, door_moon=66, door_lamp=74, door_fridge=68, small_moon=76, small_lamp=80, small_fridge=72, small_ring=70)

source, dest = sys.argv[sys.argv.index("--") + 1 :][:2]


def load(name):
    path = os.path.join(source, name + ".npy")
    return np.load(path).astype(np.float32) if os.path.exists(path) else None


def shrink(image, wide, high):
    """Averages down, or stretches up, to a size."""
    def weights(old, new):
        edges = np.linspace(0, old, new + 1)
        rows = np.zeros((new, old), np.float32)
        for i, (low, top) in enumerate(zip(edges, edges[1:])):
            if new > old:
                at = (low + top) / 2 - 0.5
                a = int(np.clip(np.floor(at), 0, old - 1))
                b = min(a + 1, old - 1)
                part = float(np.clip(at - a, 0, 1))
                rows[i, a] += 1 - part
                rows[i, b] += part
            else:
                for j in range(int(low), min(int(np.ceil(top)), old)):
                    rows[i, j] = min(top, j + 1) - max(low, j)
        return rows / rows.sum(1, keepdims=True)

    if image.shape[:2] == (high, wide):
        return image
    return np.einsum("hy,yxc,wx->hwc", weights(image.shape[0], high), image, weights(image.shape[1], wide), optimize=True)


def keep(name, image, scales):
    s = float(max(np.percentile(image.max(2), 70) * 2.2, 1e-4))
    scales[name] = s
    held = np.power(np.clip(image, 0, None) / (np.clip(image, 0, None) + s), 1 / 2.4)
    high, wide = image.shape[:2]
    kept = bpy.data.images.new(name, wide, high, alpha=False)
    kept.colorspace_settings.name = "Non-Color"
    pixels = np.ones((high, wide, 4), np.float32)
    pixels[..., :3] = held[::-1]
    kept.pixels.foreach_set(pixels.ravel())
    kept.file_format = "WEBP"
    path = os.path.join(dest, name + ".webp")
    kept.save(filepath=path, quality=QUALITY[name])
    print(f"KEPT {name} {wide}x{high} {os.path.getsize(path) // 1024} KB")


def main():
    with open(os.path.join(source, "layout.json")) as file:
        layout = json.load(file)
    parts, frames, places, scales = layout["parts"], layout["frames"], layout["places"], {}
    base = {name: load(name) for name in ("moon", "lamp", "ring", "match", "match_ring", *(f"fridge_{i}" for i in range(4)))}
    high, wide = base["lamp"].shape[:2]
    for name, image in base.items():
        if image is None:
            print(f"MISSING {name}: black")
            base[name] = np.zeros((high // 2, wide // 2, 3), np.float32)

    for name in ("moon", "lamp", "ring"):
        keep(name, base[name], scales)
    spill = base["fridge_0"].shape[:2]
    keep("fridge", np.vstack([np.hstack([base["fridge_0"], base["fridge_1"]]), np.hstack([base["fridge_2"], base["fridge_3"]])]), scales)
    keep("match", np.hstack([base["match"], base["match_ring"]]), scales)

    def cut(light, box):
        """The same place in the whole picture, for a frame that has none of its own."""
        whole = base["fridge_3" if light == "fridge" else light]
        h, w = whole.shape[:2]
        return whole[round(box[1] * h) : round(box[3] * h), round(box[0] * w) : round(box[2] * w)]

    def strip(light, part, count, size):
        """A part's frames, made the same size."""
        return [shrink(image if (image := load(f"{part}_{i}_{light}")) is not None else cut(light, parts[part]), *size) for i in range(count)]

    def size_of(part, scale):
        box = parts[part]
        return round((box[2] - box[0]) * wide * scale), round((box[3] - box[1]) * high * scale)

    # The door: a grid of its frames for each light that reaches it.
    door = size_of("door", 0.8)
    rows = -(-frames["door"] // DOOR_COLUMNS)
    for light in ("moon", "lamp", "fridge"):
        cells = strip(light, "door", frames["door"], door)
        if light == "fridge":
            cells[0] = np.zeros_like(cells[0])
        cells += [np.zeros_like(cells[0])] * (rows * DOOR_COLUMNS - len(cells))
        keep(f"door_{light}", np.vstack([np.hstack(cells[r * DOOR_COLUMNS : (r + 1) * DOOR_COLUMNS]) for r in range(rows)]), scales)

    # The small things: a row each.
    sizes = {part: size_of(part, 1) for part in SMALL}
    sheet = max(sizes[p][0] * frames[p] for p in SMALL), sum(sizes[p][1] for p in SMALL)
    cells = dict(door=[0, 0, 1 / DOOR_COLUMNS, 1 / rows], doorColumns=DOOR_COLUMNS, doorSize=[1 / DOOR_COLUMNS, 1 / rows])
    for light in LIGHTS:
        paper = np.zeros((sheet[1], sheet[0], 3), np.float32)
        y = 0
        for part in SMALL:
            w, h = sizes[part]
            for i, image in enumerate(strip(light, part, frames[part], (w, h))):
                paper[y : y + h, i * w : (i + 1) * w] = image
            cells[part] = [0, y / sheet[1], w / sheet[0], h / sheet[1]]
            y += h
        keep(f"small_{light}", paper, scales)

    # How each light falls on the places where something is drawn live, and on the room as a whole.
    whole = dict(moon=base["moon"], lamp=base["lamp"], ring=base["ring"], fridge=base["fridge_3"], match=base["match"])

    def mean(image, box):
        h, w = image.shape[:2]
        return [float(v) for v in np.median(image[round(box[1] * h) : round(box[3] * h) + 1, round(box[0] * w) : round(box[2] * w) + 1].reshape(-1, 3), 0)]

    layout["lit"] = {place: {light: mean(image, places[box]) for light, image in whole.items()} for place, box in (("tap", "kettle"), ("hob", "hob"))}
    layout["brightness"] = {light: float(np.exp(np.mean(np.log(image.mean(2) + 1e-4)))) for light, image in whole.items()}
    layout["cells"], layout["scales"] = cells, scales
    rounded = json.loads(json.dumps(layout), parse_float=lambda x: round(float(x), 6))
    with open(os.path.join(dest, "layout.js"), "w") as file:
        file.write("// Made by pack.py: where things are in the frame, and how each picture is kept.\nexport const layout = " + json.dumps(rounded) + "\n")


main()
