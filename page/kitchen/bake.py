"""Renders the kitchen one light at a time.

    blender -b --python page/kitchen/bake.py -- OUT [--width 1440] [--samples 24] [--seconds 200] [--only NAME,NAME]

Each render is one light in one pose, kept in OUT as linear light (`NAME.npy`), and is skipped when it's
already there. It stops starting new ones after `--seconds`, and exits 3 while there are some left, so
run it until it exits 0. `pack.py` turns OUT into the page's images.
"""
import argparse
import json
import math
import os
import sys
import time

import bpy
import numpy as np
from mathutils import Vector

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import scene

ASPECT = 10 / 9
DOOR_FRAMES = 20
DOOR_SIZE = 0.7
LEVER_FRAMES = 7
WATER_FRAMES = 9
FUSE_FRAMES = 4
KNOB_FRAMES = 4
FRIDGE_SPILLS = (0.12, 0.35, 0.65, 1.0)


def at(point):
    """Where a point is in the frame, from its top left corner, in 0..1."""
    camera = scene.made["camera"]
    x, y, z = Vector(point) - camera.location
    wide = 2 * math.tan(camera.data.angle / 2) * y  # the camera is level, and looks along y
    return 0.5 + x / wide, 0.5 - (z / wide - camera.data.shift_y) * ASPECT


def around(points, margin=0.006):
    seen = [at(p) for p in points]
    xs, ys = [x for x, _ in seen], [y for _, y in seen]
    low = max(min(xs) - margin, 0), max(min(ys) - margin * ASPECT, 0)
    high = min(max(xs) + margin, 1), min(max(ys) + margin * ASPECT, 1)
    return [low[0], low[1], high[0], high[1]]


def corners(low, high):
    return [(x, y, z) for x in (low[0], high[0]) for y in (low[1], high[1]) for z in (low[2], high[2])]


def layout():
    """The places things are in the frame."""
    f = scene.FRIDGE
    width = f["right"] - f["left"]
    sweep = []
    for i in range(13):
        a = math.radians(scene.DOOR_OPENS * i / 12)
        for r in (0, width + 0.02):
            for off in (0, 0.15):
                x = f["left"] + r * math.cos(a) - off * math.sin(a)
                y = f["front"] - 0.01 - r * math.sin(a) - off * math.cos(a)
                sweep += [(x, y, f["bottom"]), (x, y, f["top"])]
    sweep += corners((f["left"], f["front"], f["bottom"]), (f["right"], f["front"], f["top"]))
    base, spout, kettle, ring = scene.TAP, scene.SPOUT, scene.KETTLE, scene.RING
    pivot, k, (fx, fz) = base + scene.PIVOT, scene.KNOB, scene.FUSE
    x0, x1, z0, z1 = scene.WINDOW
    parts = dict(
        door=around(sweep, 0.008),
        lever=around([pivot + Vector((x, -0.02, z)) for x in (-0.255, 0.050) for z in (-0.045, 0.255)]),
        water=around(corners(kettle + Vector((-0.175, -0.175, 0)), kettle + Vector((0.175, 0.175, 0.27)))),
        fuse=around(corners((fx + 0.02, -0.21, fz - 0.115), (fx + 0.11, -0.09, fz + 0.115))),
        knob=around(corners(k + Vector((-0.080, -0.05, -0.080)), k + Vector((0.080, 0, 0.080)))),
    )
    places = dict(
        tap=around([base + Vector((-0.26, 0, 0)), base + Vector((0, 0, 0.75)), spout + Vector((0.06, 0, 0))]),
        ring=around(corners(k + Vector((-0.10, 0, -0.10)), k + Vector((0.10, 0, 0.10)))),
        hob=around(corners(ring + Vector((-0.24, -0.24, -0.02)), ring + Vector((0.34, 0.24, 0.28)))),
        fridge=around(corners((f["left"], f["front"] - 0.08, f["bottom"]), (f["right"], f["front"], f["top"]))),
        fuse=around(corners((fx - 0.19, -0.105, fz - 0.15), (fx + 0.19, -0.105, fz + 0.15))),
        window=around(corners((x0, 0.07, z0), (x1, 0.07, z1)), 0),
        lamp=around(corners(scene.LAMP - Vector((0.15, 0, 0.15)), scene.LAMP + Vector((0.15, 0, 0.15)))),
        matchbox=around(corners(scene.MATCHBOX - Vector((0.1, 0.05, 0)), scene.MATCHBOX + Vector((0.1, 0.05, 0.05)))),
        kettle=around(corners(kettle + Vector((-0.24, -0.1, 0)), kettle + Vector((0.26, 0.1, 0.34)))),
    )
    top = ring + Vector((0, 0, scene.PAN + 0.110))
    marks = dict(
        spout=at(spout + Vector((0, 0, 0.002))),
        kettle_low=at(kettle + Vector((0, 0, scene.WATER[0]))),
        kettle_high=at(kettle + Vector((0, 0, scene.WATER[1]))),
        kettle_lip=at(kettle + Vector((0, -0.107, 0.381)))[1],
        kettle_neck=at(kettle + Vector((0, -0.135, 0.312)))[1],
        stream=at(spout + Vector((0.014, 0, 0)))[0] - at(spout)[0],
        ring=at(ring + Vector((0, 0, 0.034))),
        ring_across=at(ring + Vector((0.100, 0, 0.034)))[0] - at(ring + Vector((0, 0, 0.034)))[0],
        ring_down=at(ring + Vector((0, -0.100, 0.034)))[1] - at(ring + Vector((0, 0, 0.034)))[1],
        flame=at(ring + Vector((0, 0, 0.034)))[1] - at(ring + Vector((0, 0, 0.034 + scene.PAN - 0.030)))[1],
        soup=at(top),
        soup_across=at(top + Vector((0.18, 0, 0)))[0] - at(top)[0],
        soup_down=at(top + Vector((0, -0.18, 0)))[1] - at(top)[1],
        match_from=at(scene.MATCHBOX + Vector((0.02, -0.03, 0.10))),
        match_to=at(ring + Vector((-0.12, -0.12, 0.035))),
        lamp=at(scene.LAMP),
        lamp_across=at(scene.LAMP + Vector((0.15, 0, 0)))[0] - at(scene.LAMP)[0],
        fridge=at(((f["left"] + f["right"]) / 2, f["front"] + 0.2, f["top"] - 0.25)),
    )
    pan = ring + Vector((0, 0, scene.PAN))
    marks.update(pan=at(pan), pan_across=at(pan + Vector((0.172, 0, 0)))[0] - at(pan)[0], pan_down=at(pan + Vector((0, -0.172, 0)))[1] - at(pan)[1])
    frames = dict(door=DOOR_FRAMES, lever=LEVER_FRAMES, water=WATER_FRAMES, fuse=FUSE_FRAMES, knob=KNOB_FRAMES)
    return dict(parts=parts, places=places, marks=marks, frames=frames, spills=FRIDGE_SPILLS)


def jobs(parts):
    """What to render: a name, a light, a pose, a crop, and the size against the full width."""
    yield "moon", "moon", {}, None, 1
    yield "lamp", "lamp", {}, None, 1
    yield "ring", "ring", dict(knob=1), None, 0.7
    for i, open_ in enumerate(FRIDGE_SPILLS):
        yield f"fridge_{i}", "fridge", dict(door=open_), None, 0.7
    yield "match", "match", {}, None, 0.5
    yield "match_ring", "match_ring", {}, None, 0.5
    yield "door_open_ring", "ring", dict(door=1, knob=1), parts["door"], DOOR_SIZE
    small = [
        *((f"lever_{i}", dict(lever=i / (LEVER_FRAMES - 1)), "lever") for i in range(LEVER_FRAMES)),
        *((f"water_{i}", dict(water_level=i / (WATER_FRAMES - 1)), "water") for i in range(WATER_FRAMES)),
        *((f"knob_{i}", dict(knob=i / (KNOB_FRAMES - 1)), "knob") for i in range(KNOB_FRAMES)),
        *((f"fuse_{i}", dict(fuse=1 - i / (FUSE_FRAMES - 1)), "fuse") for i in range(FUSE_FRAMES)),
    ]
    for light in ("moon", "lamp", "fridge", "ring"):
        for name, pose, part in small:
            yield f"{name}_{light}", light, dict(pose, door=1.0) if light == "fridge" else pose, parts[part], 1
    for light in ("lamp", "moon", "fridge"):
        for i in range(DOOR_FRAMES):
            if light == "fridge" and i == 0:
                continue
            yield f"door_{i}_{light}", light, dict(door=i / (DOOR_FRAMES - 1)), parts["door"], DOOR_SIZE


def prepare(threads):
    s = bpy.context.scene
    s.render.engine = "CYCLES"
    s.cycles.device = "CPU"
    s.cycles.use_adaptive_sampling = True
    s.cycles.adaptive_threshold = 0.03
    s.cycles.use_denoising = True
    s.cycles.denoiser = "OPENIMAGEDENOISE"
    s.cycles.max_bounces = 10
    s.cycles.diffuse_bounces = 5
    s.cycles.glossy_bounces = 4
    s.cycles.transmission_bounces = 10
    s.cycles.transparent_max_bounces = 12
    s.cycles.caustics_reflective = False
    s.cycles.caustics_refractive = False
    s.cycles.sample_clamp_indirect = 4
    s.cycles.blur_glossy = 0.5
    s.render.threads_mode = "FIXED"
    s.render.threads = threads
    s.render.use_persistent_data = True
    s.render.image_settings.file_format = "OPEN_EXR"
    s.render.image_settings.color_mode = "RGB"
    s.render.image_settings.color_depth = "16"


def render(out, name, light, pose, crop, width, samples):
    s = bpy.context.scene
    scene.pose(**pose)
    scene.only(light)
    s.render.resolution_x = width
    s.render.resolution_y = round(width / ASPECT)
    s.render.resolution_percentage = 100
    s.render.use_border = s.render.use_crop_to_border = crop is not None
    if crop:
        s.render.border_min_x, s.render.border_max_x = crop[0], crop[2]
        s.render.border_min_y, s.render.border_max_y = 1 - crop[3], 1 - crop[1]
    s.cycles.samples = samples if crop is None else samples // 2
    path = os.path.join(out, name + ".exr")
    s.render.filepath = path
    bpy.ops.render.render(write_still=True)
    image = bpy.data.images.load(path)
    wide, high = image.size
    pixels = np.empty(wide * high * image.channels, np.float32)
    image.pixels.foreach_get(pixels)
    bpy.data.images.remove(image)
    os.remove(path)
    np.save(os.path.join(out, name + ".npy"), pixels.reshape(high, wide, -1)[::-1, :, :3].astype(np.float16))


def main():
    args = argparse.ArgumentParser()
    args.add_argument("out")
    args.add_argument("--width", type=int, default=1440)
    args.add_argument("--samples", type=int, default=24)
    args.add_argument("--seconds", type=float, default=200)
    args.add_argument("--threads", type=int, default=4)
    args.add_argument("--only")
    args = args.parse_args(sys.argv[sys.argv.index("--") + 1 :])
    began = time.time()
    os.makedirs(args.out, exist_ok=True)
    scene.build()
    prepare(args.threads)
    bpy.context.view_layer.update()
    places = layout()
    with open(os.path.join(args.out, "layout.json"), "w") as file:
        json.dump(places, file, indent=1)
    wanted = args.only and args.only.split(",")
    for name, light, pose, crop, size in jobs(places["parts"]):
        if os.path.exists(os.path.join(args.out, name + ".npy")) or (wanted and name not in wanted):
            continue
        if time.time() - began > args.seconds:
            print("MORE TO DO")
            sys.exit(3)
        start = time.time()
        render(args.out, name, light, pose, crop, round(args.width * size), args.samples)
        print(f"BAKED {name} in {time.time() - start:.1f}s", flush=True)
    print("ALL BAKED")


main()
