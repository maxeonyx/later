"""Turns the bakes into the page's images and `layout.js`.

    blender -b --python page/kitchen/pack.py -- OUT DEST

A picture keeps light x as log(1 + x / dark) / range, with a `dark` and a `range` of its own, so that each of
its 256 steps is the same small part of what's there, in the shadows and in the window alike.
"""
import json
import math
import os
import sys

import bpy
import numpy as np

LIGHTS = ("moon", "lamp", "fridge", "ring")
SMALL = ("lever", "water", "fuse", "knob")
DOOR_COLUMNS = 7
QUALITY = dict(moon=90, lamp=90, ring=84, fridge=80, match=74, door_moon=78, door_lamp=82, door_fridge=78, small_moon=88, small_lamp=88, small_fridge=82, small_ring=82)

source, dest = sys.argv[sys.argv.index("--") + 1 :][:2]


def load(name):
    return np.load(os.path.join(source, name + ".npy")).astype(np.float32)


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
    painted = image[image.max(2) > 0]
    dark = max(float(np.percentile(painted.max(1), 30)) * 0.4, 1e-6)
    top = min(float(np.percentile(painted, 99.98)), 4000 * dark)
    scales[name] = [dark, math.log(1 + top / dark)]
    held = np.log1p(np.clip(image, 0, top) / dark) / scales[name][1]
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

    for name in ("moon", "lamp", "ring"):
        keep(name, base[name], scales)
    keep("fridge", np.vstack([np.hstack([base["fridge_0"], base["fridge_1"]]), np.hstack([base["fridge_2"], base["fridge_3"]])]), scales)
    keep("match", np.hstack([base["match"], base["match_ring"]]), scales)

    def size_of(part, scale):
        box = parts[part]
        return round((box[2] - box[0]) * wide * scale), round((box[3] - box[1]) * high * scale)

    # The door: a grid of its frames for each light that reaches it.
    door = tuple(reversed(load("door_0_lamp").shape[:2]))
    rows = -(-(frames["door"] + 1) // DOOR_COLUMNS)
    for light in ("moon", "lamp", "fridge"):
        paper = np.zeros((rows * door[1], DOOR_COLUMNS * door[0], 3), np.float32)
        pictures = {i: f"door_{i}_{light}" for i in range(light == "fridge", frames["door"])}  # shut, it lets no light of its own out
        if light == "moon":
            pictures[frames["door"]] = "door_open_ring"  # in the cell to spare
        for i, name in pictures.items():
            x, y = i % DOOR_COLUMNS * door[0], i // DOOR_COLUMNS * door[1]
            paper[y : y + door[1], x : x + door[0]] = shrink(load(name), *door)
        keep(f"door_{light}", paper, scales)

    # The small things: a row each.
    sizes = {part: size_of(part, 1) for part in SMALL}
    sheet = max(sizes[p][0] * frames[p] for p in SMALL), sum(sizes[p][1] for p in SMALL)
    cells = dict(door=[0, 0, 1 / DOOR_COLUMNS, 1 / rows], doorColumns=DOOR_COLUMNS, doorSize=[1 / DOOR_COLUMNS, 1 / rows])
    for light in LIGHTS:
        paper = np.zeros((sheet[1], sheet[0], 3), np.float32)
        y = 0
        for part in SMALL:
            w, h = sizes[part]
            for i in range(frames[part]):
                paper[y : y + h, i * w : (i + 1) * w] = shrink(load(f"{part}_{i}_{light}"), w, h)
            cells[part] = [0, y / sheet[1], w / sheet[0], h / sheet[1]]
            y += h
        keep(f"small_{light}", paper, scales)

    # How each light falls on the places where something is drawn live, and on the room as a whole.
    whole = dict(moon=base["moon"], lamp=base["lamp"], ring=base["ring"], fridge=base["fridge_3"], match=base["match"])

    def strong(image, box):
        h, w = image.shape[:2]
        return [float(v) for v in np.percentile(image[round(box[1] * h) : round(box[3] * h) + 1, round(box[0] * w) : round(box[2] * w) + 1].reshape(-1, 3), 80, 0)]

    layout["lit"] = {place: {light: strong(image, places[box]) for light, image in whole.items()} for place, box in (("tap", "kettle"), ("hob", "hob"))}
    layout["brightness"] = {light: float(np.exp(np.mean(np.log(image.mean(2) + 1e-4)))) for light, image in whole.items()}
    layout["cells"], layout["scales"] = cells, scales
    rounded = json.loads(json.dumps(layout), parse_float=lambda x: float(f"{float(x):.5g}"))
    with open(os.path.join(dest, "layout.js"), "w") as file:
        file.write("// Made by pack.py: where things are in the frame, and how each picture is kept.\nexport const layout = " + json.dumps(rounded) + "\n")


main()
