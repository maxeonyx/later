"""The kitchen, as Blender geometry. x is right, y is away from us, z is up, in metres.

`build()` makes it, `pose()` moves what moves, `only()` leaves one light burning.
"""
import math
import random

import bmesh
import bpy
from mathutils import Matrix, Vector

BENCH = -0.73
SINK = (-0.38, 0.44)
WINDOW = (-0.42, 0.54, 1.30, 2.00)
TAP = Vector((-0.20, -0.095, 0.92))
PIVOT = Vector((0, -0.052, 0.100))
KETTLE = Vector((0.09, -0.42, 0.868))
KETTLE_SIZE = 1.14
WATER = (0.014, 0.250)
SPOUT = Vector((0.09, -0.42, 1.405))
RING = Vector((0.97, -0.37, 0.94))
PAN = 0.142
KNOB = Vector((RING.x, -0.628, 0.762))
MATCHBOX = Vector((0.545, -0.45, 0.92))
FUSE = (1.12, 1.90)
FRIDGE = dict(left=-1.41, right=-0.79, front=-0.68, bottom=0.07, top=1.68)
FRIDGE_COLOR = (0.56, 0.82, 1.0)
LAMP = Vector((0.06, -0.95, 2.27))
LAMP_COLOR = (1.0, 0.69, 0.40)

made = {}


# ---------------------------------------------------------------- materials


def material(name, color, rough=0.5, metal=0.0, coat=0.0, bump=None, vary=0.0, **more):
    """A Principled surface. `bump` is (scale, strength), and `vary` spreads the brightness from piece to piece."""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    shader = nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*color, 1)
    shader.inputs["Roughness"].default_value = rough
    shader.inputs["Metallic"].default_value = metal
    shader.inputs["Coat Weight"].default_value = coat
    shader.inputs["Coat Roughness"].default_value = 0.08
    for key, value in more.items():
        shader.inputs[key.replace("_", " ")].default_value = value
    if bump:
        noise = nodes.new("ShaderNodeTexNoise")
        noise.inputs["Scale"].default_value = bump[0]
        noise.inputs["Detail"].default_value = 4
        lift = nodes.new("ShaderNodeBump")
        lift.inputs["Strength"].default_value = bump[1]
        lift.inputs["Distance"].default_value = 0.01
        coords = nodes.new("ShaderNodeTexCoord")
        links.new(coords.outputs["Object"], noise.inputs["Vector"])
        links.new(noise.outputs[0], lift.inputs["Height"])
        links.new(lift.outputs["Normal"], shader.inputs["Normal"])
    if vary:
        geometry = nodes.new("ShaderNodeNewGeometry")
        tint = nodes.new("ShaderNodeHueSaturation")
        spread = nodes.new("ShaderNodeMapRange")
        spread.inputs["To Min"].default_value = 1 - vary
        spread.inputs["To Max"].default_value = 1 + vary
        tint.inputs["Color"].default_value = (*color, 1)
        links.new(geometry.outputs["Random Per Island"], spread.inputs["Value"])
        links.new(spread.outputs["Result"], tint.inputs["Value"])
        links.new(tint.outputs["Color"], shader.inputs["Base Color"])
    return mat


def wood(name, light, dark, along=(1, 9, 9), rough=0.42):
    """Grain that runs along x, unless `along` stretches it another way."""
    mat = material(name, light, rough, coat=0.25)
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    shader = nodes["Principled BSDF"]
    coords = nodes.new("ShaderNodeTexCoord")
    stretch = nodes.new("ShaderNodeMapping")
    stretch.inputs["Scale"].default_value = along
    noise = nodes.new("ShaderNodeTexNoise")
    noise.inputs["Scale"].default_value = 3.2
    noise.inputs["Detail"].default_value = 7
    noise.inputs["Distortion"].default_value = 0.9
    ramp = nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].position = 0.34
    ramp.color_ramp.elements[1].position = 0.66
    ramp.color_ramp.elements[0].color = (*dark, 1)
    ramp.color_ramp.elements[1].color = (*light, 1)
    links.new(coords.outputs["Object"], stretch.inputs["Vector"])
    links.new(stretch.outputs["Vector"], noise.inputs["Vector"])
    links.new(noise.outputs[0], ramp.inputs["Fac"])
    links.new(ramp.outputs["Color"], shader.inputs["Base Color"])
    return mat


def glass(name, tint=(1, 1, 1), ior=1.45):
    """Glass that lets light straight through to what's behind it, so nothing waits for caustics."""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    nodes.clear()
    out = nodes.new("ShaderNodeOutputMaterial")
    mix = nodes.new("ShaderNodeMixShader")
    path = nodes.new("ShaderNodeLightPath")
    body = nodes.new("ShaderNodeBsdfGlass")
    body.inputs["Color"].default_value = (*tint, 1)
    body.inputs["Roughness"].default_value = 0.0
    body.inputs["IOR"].default_value = ior
    clear = nodes.new("ShaderNodeBsdfTransparent")
    clear.inputs["Color"].default_value = (*[0.9 * t for t in tint], 1)
    either = nodes.new("ShaderNodeMath")
    either.operation = "MAXIMUM"
    links.new(path.outputs["Is Shadow Ray"], either.inputs[0])
    links.new(path.outputs["Is Diffuse Ray"], either.inputs[1])
    links.new(either.outputs[0], mix.inputs[0])
    links.new(body.outputs[0], mix.inputs[1])
    links.new(clear.outputs[0], mix.inputs[2])
    links.new(mix.outputs[0], out.inputs["Surface"])
    return mat


def thin_glass(name, clear, edge):
    """A skin of glass: clear where you look straight through it, and coloured at the edges, where it's read."""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    nodes.clear()
    out = nodes.new("ShaderNodeOutputMaterial")
    facing, bend = nodes.new("ShaderNodeLayerWeight"), nodes.new("ShaderNodeMath")
    facing.inputs["Blend"].default_value = 0.5
    bend.operation = "POWER"
    bend.inputs[1].default_value = 1.7
    ramp = nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].color = (*clear, 1)
    ramp.color_ramp.elements[1].color = (*edge, 1)
    through, shine, mix = nodes.new("ShaderNodeBsdfTransparent"), nodes.new("ShaderNodeBsdfGlossy"), nodes.new("ShaderNodeMixShader")
    shine.inputs["Roughness"].default_value = 0.04
    fresnel = nodes.new("ShaderNodeFresnel")
    fresnel.inputs["IOR"].default_value = 1.5
    links.new(facing.outputs["Facing"], bend.inputs[0])
    links.new(bend.outputs[0], ramp.inputs["Fac"])
    links.new(ramp.outputs["Color"], through.inputs["Color"])
    links.new(fresnel.outputs[0], mix.inputs[0])
    links.new(through.outputs[0], mix.inputs[1])
    links.new(shine.outputs[0], mix.inputs[2])
    links.new(mix.outputs[0], out.inputs["Surface"])
    return mat


def glowing(name, color, strength):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    shader = mat.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (0.9, 0.88, 0.84, 1)
    shader.inputs["Roughness"].default_value = 0.25
    shader.inputs["Emission Color"].default_value = (*color, 1)
    shader.inputs["Emission Strength"].default_value = strength
    return mat


# ------------------------------------------------------------------- shapes


def add(name, mesh, mat, smooth=True):
    mesh.materials.append(mat)
    if smooth:
        mesh.shade_smooth()
        mesh.set_sharp_from_angle(angle=math.radians(40))
    thing = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(thing)
    made[name] = thing
    return thing


def from_bmesh(name, bm, mat, smooth=True):
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    return add(name, mesh, mat, smooth)


def round_off(thing, width, segments=4):
    bevel = thing.modifiers.new("round", "BEVEL")
    bevel.width = width
    bevel.segments = segments
    bevel.limit_method = "ANGLE"
    bevel.harden_normals = True
    return thing


def box(name, low, high, mat, round=0.008, segments=3, origin=None):
    """A box between two corners, with its edges rounded off."""
    low, high = Vector(low), Vector(high)
    origin = Vector(origin) if origin else (low + high) / 2
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1)
    for v in bm.verts:
        v.co = Vector([(low[i] + high[i]) / 2 + v.co[i] * (high[i] - low[i]) for i in range(3)]) - origin
    thing = from_bmesh(name, bm, mat)
    thing.location = origin
    return round_off(thing, round, segments) if round else thing


def lathe(name, profile, at, mat, sides=72):
    """Turns a profile of (radius, height) round the z axis."""
    bm = bmesh.new()
    rings = []
    for r, z in profile:
        if r < 1e-6:
            rings.append([bm.verts.new((0, 0, z))])
        else:
            rings.append([bm.verts.new((r * math.cos(a), r * math.sin(a), z)) for a in (2 * math.pi * i / sides for i in range(sides))])
    for below, above in zip(rings, rings[1:]):
        for i in range(sides):
            corners = [below[i % len(below)], below[(i + 1) % len(below)], above[(i + 1) % len(above)], above[i % len(above)]]
            corners = list(dict.fromkeys(corners))
            if len(corners) > 2:
                bm.faces.new(corners)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    thing = from_bmesh(name, bm, mat)
    thing.location = at
    return thing


def arc(centre, radius, start, end, steps=8):
    """Points of a profile round a corner, in degrees."""
    return [
        (centre[0] + radius * math.cos(math.radians(start + (end - start) * i / steps)), centre[1] + radius * math.sin(math.radians(start + (end - start) * i / steps)))
        for i in range(steps + 1)
    ]


def tube(name, points, radius, mat, caps=True):
    curve = bpy.data.curves.new(name, "CURVE")
    curve.dimensions = "3D"
    curve.bevel_depth = radius
    curve.bevel_resolution = 8
    curve.use_fill_caps = caps
    line = curve.splines.new("POLY")
    line.points.add(len(points) - 1)
    for point, at in zip(line.points, points):
        point.co = (*at, 1)
    line.use_smooth = True
    curve.materials.append(mat)
    thing = bpy.data.objects.new(name, curve)
    bpy.context.scene.collection.objects.link(thing)
    made[name] = thing
    return thing


def ball(name, radius, at, mat):
    return lathe(name, [(radius * math.sin(a), -radius * math.cos(a)) for a in (math.pi * i / 24 for i in range(25))], at, mat, sides=48)


def cylinder(name, radius, height, at, mat, edge=0.006, toward=None):
    """Stands on `at`, or points `toward` a direction from it."""
    edge = min(edge, radius * 0.9, height * 0.45)
    profile = [(0, 0), *arc((radius - edge, edge), edge, -90, 0, 5), *arc((radius - edge, height - edge), edge, 0, 90, 5), (0, height)]
    thing = lathe(name, profile, at, mat, sides=48)
    if toward:
        thing.rotation_mode = "QUATERNION"
        thing.rotation_quaternion = Vector(toward).to_track_quat("Z", "Y")
    return thing


def tiles(name, low, high, pitch, mat, plane, thick=0.014, gap=0.004, tilt=0.8, keep=lambda a, b: True):
    """Loose tiles laid by hand: each sits a little off true, which is what makes them glint."""
    rng = random.Random(name)
    bm = bmesh.new()
    across, up = round((high[0] - low[0]) / pitch), round((high[1] - low[1]) / pitch)
    for i in range(across):
        for j in range(up):
            a, b = low[0] + (i + 0.5) * pitch, low[1] + (j + 0.5) * pitch
            if not keep(a, b):
                continue
            size = pitch - gap
            lean = Matrix.Rotation(math.radians(rng.gauss(0, tilt)), 4, "X") @ Matrix.Rotation(math.radians(rng.gauss(0, tilt)), 4, "Y")
            place = Matrix.Translation((a, b, rng.uniform(-0.001, 0.001)))
            cube = bmesh.ops.create_cube(bm, size=1, matrix=place @ lean @ Matrix.Diagonal((size, size, thick, 1)))
            edges = {e for v in cube["verts"] for e in v.link_edges}
            bmesh.ops.bevel(bm, geom=list(edges), offset=0.003, segments=2, affect="EDGES")
    thing = from_bmesh(name, bm, mat)
    if plane == "wall":
        thing.rotation_euler = (math.radians(90), 0, 0)
    return thing


def carve(thing, tool):
    cut = thing.modifiers.new("carve", "BOOLEAN")
    cut.operation = "DIFFERENCE"
    cut.solver = "EXACT"
    cut.object = tool
    tool.hide_render = True
    return thing


# ------------------------------------------------------------------ the room


def build():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    made.clear()
    m = materials()
    room(m)
    window(m)
    bench(m)
    tap(m)
    kettle(m)
    hob(m)
    before = set(made)
    fridge(m)
    made["in_fridge"] = set(made) - before
    fuse_box(m)
    small_things(m)
    lights(m)
    camera()
    pose()


def materials():
    return dict(
        plaster=material("plaster", (0.42, 0.52, 0.47), 0.85, bump=(9, 0.18)),
        tile=material("tile", (0.74, 0.71, 0.62), 0.13, coat=0.6, bump=(26, 0.10), vary=0.16),
        grout=material("grout", (0.34, 0.31, 0.26), 0.9),
        floor=material("floor", (0.30, 0.115, 0.055), 0.30, coat=0.25, bump=(14, 0.16), vary=0.28),
        paint=material("paint", (0.026, 0.122, 0.106), 0.34, coat=0.35, bump=(60, 0.02)),
        dark=material("dark", (0.012, 0.014, 0.016), 0.5),
        oak=wood("oak", (0.50, 0.265, 0.105), (0.27, 0.115, 0.038)),
        board=wood("board", (0.42, 0.19, 0.07), (0.20, 0.075, 0.024), along=(9, 9, 1)),
        handle=wood("handle", (0.33, 0.14, 0.05), (0.14, 0.05, 0.018), along=(4, 4, 4)),
        white=material("white", (0.78, 0.74, 0.66), 0.4, coat=0.2),
        china=material("china", (0.82, 0.80, 0.74), 0.10, coat=0.8),
        brass=material("brass", (0.83, 0.53, 0.20), 0.20, metal=1.0, bump=(40, 0.02)),
        steel=material("steel", (0.62, 0.62, 0.63), 0.26, metal=1.0),
        iron=material("iron", (0.016, 0.016, 0.018), 0.42, coat=0.2, bump=(70, 0.08)),
        enamel=material("enamel", (0.045, 0.047, 0.052), 0.14, coat=0.8),
        butter=material("butter", (0.82, 0.65, 0.33), 0.20, coat=0.9),
        inside=material("inside", (0.80, 0.83, 0.84), 0.38),
        red=material("red", (0.60, 0.040, 0.020), 0.16, coat=0.9),
        soup=material("soup", (0.80, 0.23, 0.025), 0.20, bump=(18, 0.25)),
        clay=material("clay", (0.52, 0.19, 0.09), 0.75, bump=(30, 0.08)),
        leaf=material("leaf", (0.055, 0.17, 0.045), 0.45, vary=0.35),
        cloth=material("cloth", (0.68, 0.60, 0.47), 0.95, bump=(160, 0.35)),
        stripe=material("stripe", (0.50, 0.055, 0.035), 0.95, bump=(160, 0.35)),
        card=material("card", (0.72, 0.60, 0.40), 0.8),
        grey=material("grey", (0.36, 0.40, 0.38), 0.32, coat=0.5),
        yellow=material("yellow", (0.90, 0.56, 0.02), 0.4),
        milk=material("milk", (0.86, 0.85, 0.80), 0.3),
        egg=material("egg", (0.72, 0.47, 0.30), 0.55),
        tomato=material("tomato", (0.70, 0.045, 0.02), 0.2, coat=0.6),
        cheese=material("cheese", (0.86, 0.55, 0.12), 0.5),
        glass=thin_glass("glass", (0.95, 0.985, 0.98), (0.16, 0.34, 0.33)),
        shelf=glass("shelf", (0.86, 0.96, 0.94)),
        water=thin_glass("water", (0.50, 0.80, 0.88), (0.10, 0.36, 0.46)),
        hill=material("hill", (0.02, 0.03, 0.035), 1.0),
        cord=material("cord", (0.05, 0.03, 0.02), 0.7),
    )


def room(m):
    x0, x1, z0, z1 = WINDOW
    for name, low, high in (
        ("wall_left", (-3.2, 0, 0), (x0, 0.16, 3.0)),
        ("wall_right", (x1, 0, 0), (3.2, 0.16, 3.0)),
        ("wall_below", (x0, 0, 0), (x1, 0.16, z0 - 0.02)),
        ("wall_above", (x0, 0, z1), (x1, 0.16, 3.0)),
    ):
        box(name, low, high, m["plaster"], round=0)
    box("side_left", (-3.3, -9, 0), (-3.2, 0.16, 3.0), m["plaster"], round=0)
    box("side_right", (3.2, -9, 0), (3.3, 0.16, 3.0), m["plaster"], round=0)
    box("ceiling", (-3.3, -9, 3.0), (3.3, 0.16, 3.1), m["plaster"], round=0)
    box("under_floor", (-3.3, -9, -0.10), (3.3, 0.16, -0.008), m["grout"], round=0)
    tiles("floor", (-3.0, -3.6), (3.0, 0), 0.24, m["floor"], "floor", thick=0.02, gap=0.006, tilt=0.35)

    pitch = 0.105
    box("splash_grout_left", (BENCH, -0.006, 0.9), (x0 - 0.05, 0.0, 0.92 + 7 * pitch), m["grout"], round=0)
    box("splash_grout_right", (x1 + 0.05, -0.006, 0.9), (3.0, 0.0, 0.92 + 7 * pitch), m["grout"], round=0)
    box("splash_grout_below", (x0 - 0.05, -0.006, 0.9), (x1 + 0.05, 0.0, z0 - 0.02), m["grout"], round=0)
    clear = lambda a, b: not (x0 - 0.10 < a < x1 + 0.10 and b > z0 - 0.06)
    wall = tiles("splash", (BENCH, 0.92), (BENCH + 30 * pitch, 0.92 + 7 * pitch), pitch, m["tile"], "wall", keep=clear)
    wall.location.y = -0.010
    box("rail", (BENCH, -0.030, 0.92 + 7 * pitch), (x0 - 0.05, 0, 0.945 + 7 * pitch), m["oak"], round=0.006)
    box("rail_right", (x1 + 0.05, -0.030, 0.92 + 7 * pitch), (3.0, 0, 0.945 + 7 * pitch), m["oak"], round=0.006)


def window(m):
    x0, x1, z0, z1 = WINDOW
    white = m["white"]
    w = 0.055
    box("frame_left", (x0 - w, -0.025, z0), (x0, 0.05, z1 + w), white)
    box("frame_right", (x1, -0.025, z0), (x1 + w, 0.05, z1 + w), white)
    box("frame_top", (x0 - w, -0.028, z1), (x1 + w, 0.05, z1 + w), white)
    box("sill", (x0 - 0.09, -0.10, z0 - 0.035), (x1 + 0.09, 0.10, z0), white, round=0.012)
    middle = (x0 + x1) / 2
    for name, low, high in (
        ("sash_left", (x0, 0.073, z0 + 0.01), (x0 + 0.045, 0.107, z1 - 0.01)),
        ("sash_right", (x1 - 0.045, 0.073, z0 + 0.01), (x1, 0.107, z1 - 0.01)),
        ("sash_top", (x0, 0.07, z1 - 0.045), (x1, 0.11, z1)),
        ("sash_bottom", (x0, 0.07, z0), (x1, 0.11, z0 + 0.05)),
        ("sash_middle", (middle - 0.022, 0.068, z0), (middle + 0.022, 0.108, z1)),
        ("sash_across", (x0, 0.072, z0 + 0.50), (x1, 0.106, z0 + 0.535)),
    ):
        box(name, low, high, white, round=0.006)

    # Outside: a sky that emits its own dusk, and a hill in front of it.
    sky = bpy.data.materials.new("sky")
    sky.use_nodes = True
    nodes, links = sky.node_tree.nodes, sky.node_tree.links
    nodes.clear()
    out, glow = nodes.new("ShaderNodeOutputMaterial"), nodes.new("ShaderNodeEmission")
    coords, split = nodes.new("ShaderNodeTexCoord"), nodes.new("ShaderNodeSeparateXYZ")
    ramp = nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].color = (0.0042, 0.0118, 0.0290, 1)
    ramp.color_ramp.elements[1].color = (0.0011, 0.0034, 0.0115, 1)
    ramp.color_ramp.elements[0].position = 0.25
    ramp.color_ramp.elements[1].position = 0.62
    links.new(coords.outputs["Generated"], split.inputs[0])
    links.new(split.outputs["Z"], ramp.inputs["Fac"])
    links.new(ramp.outputs["Color"], glow.inputs["Color"])
    links.new(glow.outputs[0], out.inputs["Surface"])
    glow.name = "glow"
    sky_star = glowing("star", (0.80, 0.90, 1.0), 0)
    sky_star.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0, 0, 0, 1)
    box("sky", (-14, 30, -4.5), (14, 30.1, 3.5), sky, round=0)
    rng = random.Random("stars")
    for i, (across, up) in enumerate(((0.06, 0.93), (0.15, 0.71), (0.21, 0.97), (0.29, 0.84), (0.37, 0.62), (0.40, 0.94), (0.47, 0.77), (0.58, 0.90), (0.66, 0.97), (0.71, 0.81), (0.80, 0.93), (0.90, 0.88), (0.95, 0.72))):
        # Where in the window each is seen from the camera, carried out to the sky.
        far = 36.5 / 6.6
        at = Vector((-0.10 + (x0 + (x1 - x0) * across + 0.10) * far, 29.9, 2.75 + (z0 + (z1 - z0) * up - 2.75) * far))
        ball(f"star_{i}", rng.choice((0.020, 0.024, 0.034)), at, sky_star)

    bm = bmesh.new()
    steps = 160
    top = []

    def height(x):
        return -1.74 + 0.60 * math.exp(-((x - 1.5) / 1.5) ** 2) + 0.38 * math.exp(-((x + 1.7) / 1.1) ** 2) + 0.035 * math.sin(4.1 * x) + 0.02 * math.sin(11 * x + 1)

    for i in range(steps + 1):
        x = -10 + 20 * i / steps
        top.append((bm.verts.new((x, 18, height(x))), bm.verts.new((x, 18, -4))))
    for (a, b), (c, d) in zip(top, top[1:]):
        bm.faces.new((a, b, d, c))
    # Somebody lives over there.
    for x, wide, high in ((-0.80, 0.22, 0.16), (0.98, 0.18, 0.14), (1.42, 0.25, 0.18)):
        foot = min(height(x - wide / 2), height(x + wide / 2)) - 0.02
        bm.faces.new([bm.verts.new((x + a * wide, 17.9, foot + b * high)) for a, b in ((-0.5, 0), (0.5, 0), (0.5, 1), (0.62, 1), (0.06, 1.75), (-0.06, 1.75), (-0.62, 1), (-0.5, 1))])
        bm.faces.new([bm.verts.new((x + a * wide, 17.9, foot + b * high)) for a, b in ((0.22, 1.2), (0.36, 1.2), (0.36, 2.0), (0.22, 2.0))])
    from_bmesh("hill", bm, m["hill"], smooth=False)


def bench(m):
    s0, s1 = SINK
    oak, paint, brass = m["oak"], m["paint"], m["brass"]
    box("top_left", (BENCH, -0.67, 0.865), (s0, 0, 0.92), oak, round=0.010)
    box("top_right", (s1, -0.67, 0.865), (3.0, 0, 0.92), oak, round=0.010)
    box("top_back", (s0 - 0.01, -0.15, 0.865), (s1 + 0.01, 0, 0.92), oak, round=0.004)

    sink = box("sink", (s0 + 0.004, -0.71, 0.63), (s1 - 0.004, -0.145, 0.932), m["china"], round=0.030, segments=6)
    bowl = box("sink_bowl", (s0 + 0.045, -0.665, 0.866), (s1 - 0.045, -0.185, 1.2), m["china"], round=0.030, segments=6)
    carve(sink, bowl)
    cylinder("drain", 0.03, 0.004, (s1 - 0.12, -0.42, 0.865), m["steel"])

    box("carcass_left", (BENCH, -0.60, 0.10), (s0, -0.01, 0.865), m["dark"], round=0)
    box("carcass_sink", (s0, -0.60, 0.10), (s1, -0.01, 0.63), m["dark"], round=0)
    box("carcass_right", (s1, -0.60, 0.10), (3.0, -0.01, 0.865), m["dark"], round=0)
    box("kick", (BENCH, -0.54, 0.0), (3.0, -0.05, 0.10), m["dark"], round=0)

    gap = 0.006
    middle = (s0 + s1) / 2

    def front(name, x0, x1, z0, z1, knob=None):
        box(name, (x0 + gap, -0.628, z0 + gap), (x1 - gap, -0.600, z1 - gap), paint, round=0.007)
        inset = 0.05
        if z1 - z0 > 0.3:
            panel = box(name + "_panel", (x0 + inset, -0.6335, z0 + inset), (x1 - inset, -0.626, z1 - inset), paint, round=0.006)
            panel.location.y += 0.001
        if knob:
            cylinder(name + "_stem", 0.008, 0.03, (knob[0], -0.628, knob[1]), brass, toward=(0, -1, 0))
            knob_ball = ball(name + "_knob", 0.021, (knob[0], -0.664, knob[1]), brass)
            knob_ball.scale.y = 0.75

    front("door_a", BENCH, s0, 0.11, 0.70, (s0 - 0.055, 0.60))
    front("drawer_a", BENCH, s0, 0.70, 0.86, ((s0 + BENCH) / 2, 0.78))
    front("door_b", s0, middle, 0.11, 0.625, (middle - 0.05, 0.54))
    front("door_c", middle, s1, 0.11, 0.625, (middle + 0.05, 0.54))
    end = 2 * RING.x - s1
    front("door_d", s1, RING.x, 0.11, 0.665, (RING.x - 0.055, 0.57))
    front("door_e", RING.x, end, 0.11, 0.665, (RING.x + 0.055, 0.57))
    front("fascia", s1, end, 0.665, 0.86)
    front("door_f", end, 2.5, 0.11, 0.86)


def tap(m):
    brass = m["brass"]
    base = TAP
    out = Vector((SPOUT.x - base.x, SPOUT.y - base.y, 0))
    reach = out.length
    out.normalize()
    cylinder("tap_foot", 0.062, 0.024, base, brass)
    cylinder("tap_body", 0.044, 0.15, base + Vector((0, 0, 0.018)), brass, edge=0.012)
    cylinder("tap_collar", 0.036, 0.024, base + Vector((0, 0, 0.165)), brass)
    neck = 1.500
    points = [base + Vector((0, 0, 0.10 + (neck - base.z - 0.10) * i / 6)) for i in range(7)]
    for i in range(1, 29):
        a = math.pi * i / 28
        points.append(Vector((base.x, base.y, neck)) + out * (reach / 2 * (1 - math.cos(a))) + Vector((0, 0, reach / 2 * math.sin(a))))
    points += [Vector((SPOUT.x, SPOUT.y, z)) for z in (1.475, 1.45, 1.43)]
    tube("tap_neck", points, 0.0255, brass)
    cylinder("tap_mouth", 0.033, 0.050, SPOUT, brass, edge=0.006)

    # The lever turns in the plane we look at, on a pivot in front of the body.
    pivot = base + PIVOT
    cylinder("tap_valve", 0.036, 0.03, base + Vector((0, -0.030, PIVOT.z)), brass, toward=(0, -1, 0))
    hub = cylinder("lever_hub", 0.032, 0.022, (0, -0.008, 0), brass, toward=(0, -1, 0))
    arm = tube("lever_arm", [(0, -0.020, 0), (-0.06, -0.024, 0.004), (-0.170, -0.024, 0.012)], 0.0145, brass)
    grip = ball("lever_grip", 0.045, (-0.200, -0.024, 0.014), m["china"])
    lever = bpy.data.objects.new("lever", None)
    bpy.context.scene.collection.objects.link(lever)
    lever.location = pivot
    made["lever"] = lever
    for part in (hub, arm, grip):
        part.parent = lever


def kettle(m):
    body = [
        (0.0, 0.004), (0.118, 0.004), *arc((0.123, 0.024), 0.020, -80, -8, 5), (0.157, 0.070), (0.170, 0.125), (0.166, 0.180), (0.146, 0.234), (0.114, 0.276), (0.096, 0.298), (0.094, 0.320), (0.103, 0.334),
    ]
    parts = [lathe("kettle", body, KETTLE, m["glass"])]
    parts.append(lathe("kettle_band", [(0.119, 0.0), (0.127, 0.0), (0.136, 0.018), (0.132, 0.023), (0.119, 0.0)], KETTLE, m["steel"]))
    parts.append(lathe("kettle_neck", [(0.097, 0.280), (0.120, 0.274), (0.112, 0.296), (0.100, 0.310), (0.097, 0.280)], KETTLE, m["steel"]))
    grip = [Vector(p) for p in ((0.114, 0.01, 0.284), (0.176, 0.01, 0.312), (0.232, 0.01, 0.298), (0.252, 0.01, 0.244), (0.242, 0.01, 0.166), (0.208, 0.01, 0.104), (0.156, 0.01, 0.084))]
    parts.append(tube("kettle_grip", smooth(grip), 0.017, m["handle"]))
    lip = [Vector(p) for p in ((-0.138, 0, 0.196), (-0.184, 0, 0.226), (-0.214, 0, 0.276), (-0.238, 0, 0.300))]
    parts.append(tube("kettle_spout", smooth(lip), 0.019, m["steel"]))
    for part in parts:
        part.location, part.scale = KETTLE, [KETTLE_SIZE] * 3
    made["water_shape"] = [((r - 0.004) * KETTLE_SIZE, z * KETTLE_SIZE) for r, z in body[1:13] if r > 0]


def smooth(points, steps=8):
    """A Catmull-Rom line through the points."""
    line = []
    padded = [points[0] * 2 - points[1], *points, points[-1] * 2 - points[-2]]
    for a, b, c, d in zip(padded, padded[1:], padded[2:], padded[3:]):
        for i in range(steps):
            t = i / steps
            line.append(0.5 * (2 * b + (c - a) * t + (2 * a - 5 * b + 4 * c - d) * t * t + (3 * b - a - 3 * c + d) * t ** 3))
    return [*line, points[-1]]


def water(level):
    """The kettle's water, up to a level from empty to full."""
    old = made.pop("kettle_water", None)
    if old:
        bpy.data.objects.remove(old, do_unlink=True)
    if level <= 0:
        return
    shape = made["water_shape"]
    top = WATER[0] + (WATER[1] - WATER[0]) * level
    profile = [(0, 0.010)] + [(r, max(z, 0.010)) for r, z in shape if z < top]
    for (r0, z0), (r1, z1) in zip(shape, shape[1:]):
        if z0 < top <= z1:
            profile.append((r0 + (r1 - r0) * (top - z0) / (z1 - z0), top))
    lathe("kettle_water", [*profile, (0, top)], KETTLE, bpy.data.materials["water"])


def hob(m):
    x, y, z = RING
    box("hob", (x - 0.30, y - 0.245, 0.918), (x + 0.30, y + 0.245, z), m["enamel"], round=0.012, segments=4)
    lathe("burner_dish", [(0.0, 0.001), (0.150, 0.001), (0.160, 0.006), (0.152, 0.008), (0, 0.004)], (x, y, z), m["steel"])
    lathe("burner", [(0.0, 0.0), (0.094, 0.0), (0.097, 0.020), (0.090, 0.027), (0.076, 0.031), (0, 0.033)], (x, y, z), m["iron"])
    for i in range(4):
        a = math.radians(45 + 90 * i)
        inner, outer = 0.070, 0.215
        foot = [Vector((x + r * math.cos(a), y + r * math.sin(a), h)) for r, h in ((outer, z), (outer, z + PAN - 0.030), (outer - 0.02, z + PAN - 0.010), (inner, z + PAN - 0.008))]
        tube(f"trivet_{i}", foot, 0.0085, m["iron"])

    base = z + PAN
    radius = 0.190
    outer = [(0, 0), *arc((radius - 0.030, 0.030), 0.030, -90, -5, 8), (radius + 0.004, 0.150), *arc((radius + 0.004, 0.156), 0.007, -40, 170, 8)]
    inner = [(radius - 0.006, 0.150), *arc((radius - 0.036, 0.036), 0.028, -5, -90, 8), (0, 0.008)]
    lathe("pan", [*outer, *inner], (x, y, base), m["red"])
    lathe("soup", [(0, 0.108), (0.12, 0.108), (radius - 0.008, 0.110)], (x, y, base), m["soup"])
    grip = [Vector(p) for p in ((x + 0.150, y - 0.120, base + 0.122), (x + 0.195, y - 0.165, base + 0.134), (x + 0.240, y - 0.220, base + 0.144), (x + 0.300, y - 0.300, base + 0.152))]
    tube("pan_grip", smooth(grip), 0.019, m["handle"])
    tube("pan_root", smooth(grip[:2]), 0.022, m["steel"])

    cylinder("knob_plate", 0.078, 0.008, KNOB, m["brass"], toward=(0, -1, 0))
    knob = cylinder("knob", 0.060, 0.040, KNOB + Vector((0, -0.006, 0)), m["china"], edge=0.012, toward=(0, -1, 0))
    mark = box("knob_mark", (-0.008, -0.004, 0.006), (0.008, 0.004, 0.054), m["red"], round=0.002, origin=(0, 0, 0))
    mark.location = KNOB + Vector((0, -0.047, 0))
    return knob


def fridge(m):
    f = FRIDGE
    left, right, front, bottom, top = f["left"], f["right"], f["front"], f["bottom"], f["top"]
    butter, inside = m["butter"], m["inside"]
    shell = box("fridge", (left, front, bottom), (right, -0.03, top), butter, round=0.095, segments=10)
    wall = 0.055
    hollow = box("fridge_hollow", (left + wall, front - 0.3, bottom + 0.10), (right - wall, -0.092, top - wall), inside, round=0.035, segments=6)
    carve(shell, hollow)
    lining = box("fridge_lining", (left + wall - 0.004, front + 0.012, bottom + 0.096), (right - wall + 0.004, -0.08, top - wall + 0.004), inside, round=0.035, segments=6)
    lining_hollow = box("fridge_lining_hollow", (left + wall + 0.002, front - 0.3, bottom + 0.102), (right - wall - 0.002, -0.108, top - wall - 0.002), inside, round=0.033, segments=6)
    carve(lining, lining_hollow)
    for i, x in enumerate((left + 0.10, right - 0.10)):
        cylinder(f"fridge_foot_{i}", 0.025, 0.08, (x, front + 0.07, 0), m["dark"])
        cylinder(f"fridge_heel_{i}", 0.025, 0.08, (x, -0.10, 0), m["dark"])

    x0, x1 = left + wall + 0.006, right - wall - 0.006
    shelves = (0.50, 0.81, 1.12)
    for i, z in enumerate(shelves):
        box(f"fridge_shelf_{i}", (x0, front + 0.05, z), (x1, -0.115, z + 0.010), m["shelf"], round=0.002)
        box(f"fridge_trim_{i}", (x0, front + 0.04, z - 0.004), (x1, front + 0.052, z + 0.014), m["steel"], round=0.003)
    box("fridge_drawer", (x0 + 0.01, front + 0.05, 0.20), (x1 - 0.01, -0.14, 0.42), m["shelf"], round=0.02)

    rng = random.Random("eggs")
    for i in range(5):
        egg = ball(f"egg_{i}", 0.030, (x0 + 0.09 + 0.07 * i, front + 0.16, 0.81 + 0.042), m["egg"])
        egg.scale = (0.85, 0.85, 1.12)
        egg.rotation_euler = (rng.uniform(-0.2, 0.2), rng.uniform(-0.2, 0.2), 0)
    box("egg_tray", (x0 + 0.045, front + 0.11, 0.818), (x0 + 0.045 + 0.375, front + 0.21, 0.843), m["card"], round=0.006)
    for i, (x, y, r) in enumerate(((x0 + 0.13, 0.22, 0.052), (x0 + 0.235, 0.17, 0.048), (x0 + 0.20, 0.30, 0.050))):
        ball(f"tomato_{i}", r, (x, front + y, 0.21 + r), m["tomato"])
    wedge = box("cheese", (x1 - 0.23, front + 0.12, 0.512), (x1 - 0.05, front + 0.26, 0.61), m["cheese"], round=0.010)
    wedge.rotation_euler.z = 0.25
    lathe("jar", [(0, 0), (0.052, 0), (0.058, 0.01), (0.058, 0.11), (0.046, 0.125), (0.046, 0.14), (0, 0.14)], (x0 + 0.13, front + 0.20, 0.512), m["tomato"])
    lathe("jar_lid", [(0, 0), (0.052, 0), (0.052, 0.022), (0, 0.022)], (x0 + 0.13, front + 0.20, 0.512 + 0.138), m["brass"])

    bottle = [(0, 0), (0.045, 0), (0.054, 0.010), (0.054, 0.150), (0.048, 0.180), (0.028, 0.225), (0.026, 0.262), (0.031, 0.268), (0.031, 0.282), (0, 0.283)]
    lathe("milk", bottle, (x1 - 0.13, front + 0.17, 1.132), m["milk"])
    lathe("milk_cap", [(0, 0), (0.033, 0), (0.033, 0.016), (0, 0.018)], (x1 - 0.13, front + 0.17, 1.132 + 0.276), m["red"])

    # The door hangs from its left edge.
    hinge = bpy.data.objects.new("fridge_hinge", None)
    bpy.context.scene.collection.objects.link(hinge)
    hinge.location = (left + 0.015, front - 0.008, 0)
    made["fridge_hinge"] = hinge
    thick = 0.075
    width = right - left

    def hang(thing):
        thing.location -= hinge.location
        thing.parent = hinge
        return thing

    door = box("fridge_door", (left, front - 0.010 - thick, bottom + 0.015), (right, front - 0.010, top - 0.004), butter, round=0.060, segments=8)
    hang(door)
    hang(box("fridge_seal", (left + 0.045, front - 0.012, bottom + 0.07), (right - 0.045, front - 0.002, top - 0.05), m["grey"], round=0.004))
    hang(box("door_lining", (left + 0.055, front - 0.014, bottom + 0.08), (right - 0.055, front + 0.004, top - 0.06), inside, round=0.006))
    for i, z in enumerate((0.40, 0.80, 1.20)):
        hang(box(f"door_shelf_{i}", (left + 0.075, front - 0.008, z), (right - 0.075, front + 0.095, z + 0.014), inside, round=0.005))
        hang(box(f"door_rail_{i}", (left + 0.075, front + 0.084, z), (right - 0.075, front + 0.095, z + 0.075), m["shelf"], round=0.004))
    hang(lathe("sauce", [(0, 0), (0.034, 0), (0.036, 0.14), (0.016, 0.19), (0.016, 0.225), (0, 0.226)], (left + 0.18, front + 0.045, 0.815), m["red"]))
    hang(lathe("juice", [(0, 0), (0.038, 0), (0.040, 0.18), (0.020, 0.23), (0.020, 0.262), (0, 0.264)], (left + 0.32, front + 0.045, 0.415), m["cheese"]))
    grip_x = right - 0.085
    grip = [Vector((grip_x, front - thick - 0.012 - d, z)) for d, z in ((-0.004, 0.94), (0.030, 0.95), (0.050, 0.99), (0.053, 1.11), (0.050, 1.23), (0.030, 1.27), (-0.004, 1.28))]
    hang(tube("fridge_grip", smooth(grip), 0.0175, m["steel"]))
    badge = tube("fridge_badge", [Vector((left + width / 2 - 0.10 + 0.20 * i / 24, front - thick - 0.014, 1.49 + 0.010 * math.sin(i / 24 * 4 * math.pi))) for i in range(25)], 0.0055, m["steel"])
    hang(badge)


def fuse_box(m):
    x, z = FUSE
    box("fuse_back", (x - 0.225, -0.012, z - 0.185), (x + 0.225, 0, z + 0.185), m["oak"], round=0.008)
    box("fuse_box", (x - 0.19, -0.105, z - 0.15), (x + 0.19, -0.008, z + 0.15), m["grey"], round=0.022, segments=5)
    box("fuse_slot", (x + 0.035, -0.109, z - 0.095), (x + 0.095, -0.100, z + 0.095), m["dark"], round=0.004)
    tube("fuse_pipe", [Vector((x - 0.10, -0.045, zz)) for zz in (z + 0.14, z + 0.5, 3.0)], 0.014, m["grey"])
    pivot = bpy.data.objects.new("fuse_pivot", None)
    bpy.context.scene.collection.objects.link(pivot)
    pivot.location = (x + 0.065, -0.095, z)
    made["fuse_pivot"] = pivot
    stem = tube("fuse_stem", [(0, 0, 0), (0, -0.095, 0)], 0.011, m["steel"])
    grip = cylinder("fuse_grip", 0.031, 0.085, (0, -0.075, 0), m["red"], edge=0.020, toward=(0, -1, 0))
    for part in (stem, grip):
        part.parent = pivot
    cylinder("fuse_hub", 0.018, 0.05, (x + 0.040, -0.098, z), m["steel"], toward=(1, 0, 0))

    # A small enamel plate with a bolt of lightning.
    cx, cz = x - 0.075, z + 0.005
    bm = bmesh.new()
    corners = [bm.verts.new((cx + 0.070 * math.cos(a), -0.1075, cz - 0.012 + 0.070 * math.sin(a))) for a in (math.radians(90 + 120 * i) for i in range(3))]
    bm.faces.new(corners)
    from_bmesh("fuse_sign", bm, m["yellow"], smooth=False)
    bm = bmesh.new()
    bolt = ((0.010, 0.036), (-0.020, -0.006), (-0.002, -0.006), (-0.010, -0.040), (0.020, 0.006), (0.002, 0.006))
    bm.faces.new([bm.verts.new((cx + a * 0.85, -0.1085, cz - 0.012 + b * 0.85)) for a, b in bolt])
    from_bmesh("fuse_bolt", bm, m["dark"], smooth=False)


def small_things(m):
    # Matches
    x, y, z = MATCHBOX
    card = box("matchbox", (x - 0.075, y - 0.045, z), (x + 0.075, y + 0.045, z + 0.042), m["red"], round=0.003)
    label = box("matchbox_label", (x - 0.052, y - 0.032, z + 0.0415), (x + 0.052, y + 0.032, z + 0.0432), m["yellow"], round=0)
    tray = box("matchbox_tray", (x - 0.110, y - 0.040, z + 0.004), (x - 0.02, y + 0.040, z + 0.036), m["card"], round=0.002)
    for part in (card, label, tray):
        part.location = Vector((x, y, 0)) + Matrix.Rotation(0.32, 3, "Z") @ (part.location - Vector((x, y, 0)))
        part.rotation_euler.z = 0.32

    # A plant on the sill, dark against the sky
    pot = Vector((WINDOW[1] - 0.13, -0.030, WINDOW[2]))
    lathe("pot", [(0, 0), (0.038, 0), (0.050, 0.075), (0.056, 0.076), (0.056, 0.095), (0.047, 0.095), (0.044, 0.080), (0, 0.078)], pot, m["clay"])
    rng = random.Random("leaves")
    bm = bmesh.new()
    for i in range(22):
        a, lean, reach = rng.uniform(0, 2 * math.pi), rng.uniform(0.15, 0.95), rng.uniform(0.09, 0.20)
        wide = rng.uniform(0.014, 0.022)
        along = Vector((math.cos(a), 0.55 * math.sin(a), 0))
        side = Vector((-math.sin(a), 0.55 * math.cos(a), 0)).normalized()
        last = None
        for j in range(7):
            t = j / 6
            centre = along * (reach * lean * t) + Vector((0, 0, 0.085 + reach * (t - 0.38 * lean * t * t)))
            half = wide * math.sin(math.pi * min(t * 0.92 + 0.08, 1)) + 0.0008
            pair = bm.verts.new(centre + side * half), bm.verts.new(centre - side * half)
            if last:
                bm.faces.new((last[0], last[1], pair[1], pair[0]))
            last = pair
    from_bmesh("plant", bm, m["leaf"]).location = pot

    # A board and a jar of spoons, between the fridge and the window
    board = box("board", (-0.70, -0.022, 0.925), (-0.49, 0.0, 1.25), m["board"], round=0.012, origin=(-0.595, 0, 0.925))
    board.rotation_euler.x = math.radians(9)
    board.location.y = -0.088
    crock = Vector((-0.585, -0.21, 0.92))
    lathe("crock", [(0, 0), (0.050, 0), (0.060, 0.012), (0.062, 0.125), (0.066, 0.135), (0.056, 0.135), (0.054, 0.02), (0, 0.02)], crock, m["china"])
    for i, (dx, dy, long) in enumerate(((-0.055, 0.02, 0.300), (0.030, 0.03, 0.275), (0.004, -0.02, 0.325))):
        tip = crock + Vector((dx, dy, long))
        tube(f"spoon_{i}", [crock + Vector((-dx * 0.4, -dy * 0.4, 0.03)), tip], 0.0068, m["handle"])
        bowl = ball(f"spoon_bowl_{i}", 0.026, tip + Vector((dx * 0.10, 0, 0.018)), m["handle"])
        bowl.scale = (0.85, 0.35, 1.25)

    # A tea towel over the cupboard door
    towel = [(-0.68, "cloth"), (-0.655, "stripe"), (-0.638, "cloth"), (-0.482, "stripe"), (-0.465, "cloth"), (-0.44, None)]
    for i, ((x0, mat), (x1, _)) in enumerate(zip(towel, towel[1:])):
        bm = bmesh.new()
        columns = 10
        rows = [(-0.640, 0.872), (-0.684, 0.880), (-0.692, 0.860), (-0.690, 0.70), (-0.688, 0.52), (-0.690, 0.44)]
        grid = [[bm.verts.new((x0 + (x1 - x0) * c / columns, y + 0.006 * math.sin(38 * (x0 + (x1 - x0) * c / columns) + z) * (z < 0.87), z)) for c in range(columns + 1)] for y, z in rows]
        for low, high in zip(grid, grid[1:]):
            for c in range(columns):
                bm.faces.new((low[c], low[c + 1], high[c + 1], high[c]))
        cloth = from_bmesh(f"towel_{i}", bm, m[mat])
        cloth.modifiers.new("thick", "SOLIDIFY").thickness = 0.004


# --------------------------------------------------------------- the lights


def lights(m):
    def light(name, kind, at, energy, color, **more):
        data = bpy.data.lights.new(name, kind)
        data.energy = energy
        data.color = color
        for key, value in more.items():
            setattr(data, key, value)
        thing = bpy.data.objects.new(name, data)
        bpy.context.scene.collection.objects.link(thing)
        thing.location = at
        made[name] = thing
        return thing

    def falls_on(bulb, names):
        lit = bpy.data.collections.new(bulb.name)
        for name in names:
            lit.objects.link(made[name])
        bulb.light_linking.receiver_collection = lit

    shapes = {name for name, thing in made.items() if getattr(thing, "type", None) in ("MESH", "CURVE")}
    moon = light("moon", "SUN", (0, 0, 5), 1.3, (0.55, 0.72, 1.0), angle=math.radians(0.8))
    moon.rotation_mode = "QUATERNION"
    moon.rotation_quaternion = Vector((-0.11, -0.62, -0.77)).to_track_quat("-Z", "Y")
    # The sky outside is small in the frame, so its light comes through the window as a sheet.
    x0, x1, z0, z1 = WINDOW
    sky = light("sky_light", "AREA", ((x0 + x1) / 2, 0.14, (z0 + z1) / 2), 2.4, (0.42, 0.62, 1.0), shape="RECTANGLE", size=x1 - x0, size_y=z1 - z0)
    sky.rotation_euler = (math.radians(-90), 0, 0)
    sky.visible_camera = False
    sky.visible_glossy = False

    opal = glowing("globe", LAMP_COLOR, 0)
    nodes, links = opal.node_tree.nodes, opal.node_tree.links
    facing, ramp = nodes.new("ShaderNodeLayerWeight"), nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].color = (1.0, 0.84, 0.60, 1)
    ramp.color_ramp.elements[1].color = (0.50, 0.27, 0.10, 1)
    ramp.color_ramp.elements[0].position = 0.25
    links.new(facing.outputs["Facing"], ramp.inputs["Fac"])
    links.new(ramp.outputs["Color"], nodes["Principled BSDF"].inputs["Emission Color"])
    globe = ball("lamp_globe", 0.150, LAMP, opal)
    globe.visible_shadow = globe.visible_diffuse = False
    light("lamp", "POINT", LAMP, 62, LAMP_COLOR, shadow_soft_size=0.15).visible_camera = False
    cylinder("lamp_cap", 0.052, 0.045, LAMP + Vector((0, 0, 0.135)), m["brass"], edge=0.012)
    tube("lamp_cord", [LAMP + Vector((0, 0, h)) for h in (0.17, 0.5, 0.66)], 0.006, m["cord"])

    f = FRIDGE
    # One bulb for what's in the fridge, and one, brighter, for what its light falls on outside.
    middle = (f["left"] + f["right"]) / 2
    within = [light("fridge_light", "AREA", (middle, f["front"] + 0.16, f["top"] - 0.075), 1.1, FRIDGE_COLOR, shape="RECTANGLE", size=0.42, size_y=0.12)]
    within.append(light("fridge_glow", "POINT", (middle, f["front"] + 0.02, 0.95), 0.5, FRIDGE_COLOR, shadow_soft_size=0.2))
    spill = light("fridge_spill", "POINT", (middle, f["front"], 1.05), 7, FRIDGE_COLOR, shadow_soft_size=0.22)
    falls_on(spill, shapes - made["in_fridge"])
    for bulb in within:
        falls_on(bulb, shapes & made["in_fridge"])

    # The hob is so near the flames that it needs dimmer ones, or it would outshine them, and a red pan under
    # blue light is black, so it has whiter ones.
    hob = {name for name in shapes if name in ("hob", "burner", "burner_dish") or name.startswith("trivet")}
    pan = {"pan", "soup", "pan_root", "pan_grip"}
    for i in range(10):
        a = 2 * math.pi * i / 10
        at = RING + Vector((0.118 * math.cos(a), 0.118 * math.sin(a), 0.055))
        for name, names, energy, color in (("room", shapes - hob - pan, 0.42, (0.075, 0.27, 1.0)), ("hob", hob, 0.003, (0.075, 0.27, 1.0)), ("pan", pan, 0.012, (0.55, 0.42, 1.0))):
            falls_on(light(f"flame_{name}_{i}", "POINT", at, energy, color, shadow_soft_size=0.012), names)
    light("match_light", "POINT", MATCHBOX + Vector((0.02, -0.03, 0.16)), 2.2, (1.0, 0.50, 0.16), shadow_soft_size=0.02)
    light("match_ring_light", "POINT", RING + Vector((-0.15, -0.16, 0.10)), 2.2, (1.0, 0.50, 0.16), shadow_soft_size=0.02)


def only(which):
    """Leaves one light burning."""
    show = {
        "moon": ("moon", "sky_light"),
        "lamp": ("lamp",),
        "fridge": ("fridge_light", "fridge_glow", "fridge_spill"),
        "ring": tuple(name for name in made if name.startswith("flame_")),
        "match": ("match_light",),
        "match_ring": ("match_ring_light",),
    }[which]
    for name, thing in made.items():
        if getattr(thing, "type", None) == "LIGHT":
            thing.hide_render = name not in show
    bpy.data.materials["globe"].node_tree.nodes["Principled BSDF"].inputs["Emission Strength"].default_value = 2.4 if which == "lamp" else 0.0
    bpy.data.materials["sky"].node_tree.nodes["glow"].inputs["Strength"].default_value = 1.0 if which == "moon" else 0.0
    bpy.data.materials["star"].node_tree.nodes["Principled BSDF"].inputs["Emission Strength"].default_value = 0.16 if which == "moon" else 0.0


# ------------------------------------------------------------- what can move

DOOR_OPENS = 101
LEVER_TURNS = 68


def pose(door=0.0, lever=0.0, water_level=0.0, fuse=1.0, knob=0.0, milk=0.0):
    made["fridge_hinge"].rotation_euler.z = math.radians(-DOOR_OPENS * door)
    made["lever"].rotation_euler.y = math.radians(LEVER_TURNS * lever)
    made["fuse_pivot"].rotation_euler.x = math.radians(-38 + 76 * (1 - fuse))
    made["knob_mark"].rotation_euler.y = math.radians(-90 * knob)
    # What spills out comes from just inside the opening, and leans out with the door.
    made["fridge_spill"].location.y = FRIDGE["front"] + 0.10 - 0.30 * door
    water(water_level)


def camera():
    data = bpy.data.cameras.new("camera")
    data.sensor_fit = "HORIZONTAL"
    data.angle = 2 * math.atan(1.55 / 6.2)
    thing = bpy.data.objects.new("camera", data)
    bpy.context.scene.collection.objects.link(thing)
    # Level, so that what's upright stays upright, and shifted down to look at the kitchen from a little above.
    thing.location = (-0.10, -6.6, 2.75)
    thing.rotation_euler = (math.radians(90), 0, 0)
    data.shift_y = (1.10 - 2.75) / 3.10
    bpy.context.scene.camera = thing
    made["camera"] = thing
