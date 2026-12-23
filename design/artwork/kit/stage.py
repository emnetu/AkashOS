"""The studio: an empty scene, a camera, lights, meshes and a short way to write materials.

Everything is in metres. Runs inside Blender.
"""

import math
import os
from pathlib import Path

import bpy
import numpy as np
from mathutils import Matrix, Vector

CACHE = Path(os.environ["ARTWORK_CACHE"])
QUALITY = os.environ.get("ARTWORK_QUALITY", "draft")


def clear():
    bpy.ops.wm.read_factory_settings(use_empty=True)


# Meshes


def link(thing):
    bpy.context.scene.collection.objects.link(thing)
    return thing


def mesh(name, points, faces, material=None, smooth=True, uv=None, values=None, sharp=None):
    """A mesh from arrays. `values` are per-point numbers a material can read by name."""
    data = bpy.data.meshes.new(name)
    if isinstance(faces, np.ndarray) and len(faces) > 20000:
        # The usual way takes minutes for a million points.
        points, corners = np.asarray(points, np.float32), faces.shape[1]
        data.vertices.add(len(points))
        data.vertices.foreach_set("co", points.ravel())
        data.loops.add(faces.size)
        data.loops.foreach_set("vertex_index", faces.astype(np.int32).ravel())
        data.polygons.add(len(faces))
        data.polygons.foreach_set("loop_start", np.arange(0, faces.size, corners, dtype=np.int32))
        data.update(calc_edges=True)
    else:
        data.from_pydata(np.asarray(points, float).tolist(), [], [tuple(int(i) for i in f) for f in faces])
        data.update()
    if smooth:
        data.shade_smooth()
    if uv is not None:
        layer = data.uv_layers.new(name="UVMap")
        corners = np.empty(len(data.loops), np.int32)
        data.loops.foreach_get("vertex_index", corners)
        layer.uv.foreach_set("vector", np.asarray(uv, np.float32)[corners].ravel())
    for key, numbers in (values or {}).items():
        data.attributes.new(key, "FLOAT", "POINT").data.foreach_set("value", np.asarray(numbers, np.float32).ravel())
    if sharp is not None:
        ends = np.empty(len(data.edges) * 2, np.int32)
        data.edges.foreach_get("vertices", ends)
        ends = ends.reshape(-1, 2)
        flags = np.asarray(sharp, bool)
        data.attributes.new("sharp_edge", "BOOLEAN", "EDGE").data.foreach_set("value", flags[ends[:, 0]] & flags[ends[:, 1]])
    if material:
        data.materials.append(material)
    return link(bpy.data.objects.new(name, data))


def sheet(name, grid, material=None, uv=None, values=None, closed=False, **options):
    """A surface from a rows x columns grid of points."""
    grid = np.asarray(grid, float)
    rows, columns = grid.shape[:2]
    index = np.arange(rows * columns).reshape(rows, columns)
    if closed:
        index = np.concatenate([index, index[:, :1]], axis=1)
    faces = np.stack([index[:-1, :-1], index[:-1, 1:], index[1:, 1:], index[1:, :-1]], axis=-1).reshape(-1, 4)
    flat = lambda field, width: None if field is None else np.asarray(field, float).reshape(-1, width)
    if values:
        values = {key: np.asarray(v, float).ravel() for key, v in values.items()}
    if "sharp" in options and options["sharp"] is not None:
        options["sharp"] = np.asarray(options["sharp"]).ravel()
    return mesh(name, grid.reshape(-1, 3), faces, material, uv=flat(uv, 2), values=values, **options)


def bevel(thing, width, segments=3, angle=35):
    modifier = thing.modifiers.new("Bevel", "BEVEL")
    modifier.width = width
    modifier.segments = segments
    modifier.limit_method = "ANGLE"
    modifier.angle_limit = math.radians(angle)
    modifier.harden_normals = True
    return thing


def box(name, size, at=(0, 0, 0), material=None, edge=0.002, turn=(0, 0, 0)):
    x, y, z = (s / 2 for s in size)
    points = [(i * x, j * y, k * z) for k in (-1, 1) for j in (-1, 1) for i in (-1, 1)]
    faces = [(0, 2, 3, 1), (4, 5, 7, 6), (0, 1, 5, 4), (2, 6, 7, 3), (0, 4, 6, 2), (1, 3, 7, 5)]
    # Smooth shading without a bevel would bend a flat face, and glass would show it.
    thing = mesh(name, points, faces, material, smooth=bool(edge))
    thing.location = at
    thing.rotation_euler = turn
    return bevel(thing, edge) if edge else thing


def plane(name, width, depth, at=(0, 0, 0), material=None, turn=(0, 0, 0)):
    x, y = width / 2, depth / 2
    corners = [(-x, -y, 0), (x, -y, 0), (x, y, 0), (-x, y, 0)]
    thing = mesh(name, corners, [(0, 1, 2, 3)], material, uv=[(p[0], p[1]) for p in corners])
    thing.location = at
    thing.rotation_euler = turn
    return thing


def lathe(name, profile, material=None, sides=160, at=(0, 0, 0), axis=(0, 0, 1), sharp=25):
    """Turns a profile of (radius, height) pairs around `axis`."""
    profile = np.asarray(profile, float)
    around = np.linspace(0, 2 * math.pi, sides, endpoint=False)
    ring = np.stack([np.cos(around), np.sin(around), np.zeros(sides)], -1)
    grid = profile[:, None, :1] * ring[None] + profile[:, None, 1:] * np.array([0, 0, 1.0])
    thing = sheet(name, grid[:, ::-1], material, closed=True)
    thing.data.set_sharp_from_angle(angle=math.radians(sharp))
    thing.matrix_world = Matrix.Translation(at) @ Vector((0, 0, 1)).rotation_difference(Vector(axis)).to_matrix().to_4x4()
    return thing


def frames(path):
    """A steady frame along a path, so a swept shape does not twist."""
    path = np.asarray(path, float)
    along = np.gradient(path, axis=0)
    along /= np.linalg.norm(along, axis=1, keepdims=True)
    side = np.cross(along[0], (0, 0, 1.0))
    if np.linalg.norm(side) < 1e-4:
        side = np.cross(along[0], (0, 1.0, 0))
    side /= np.linalg.norm(side)
    sides = [side]
    for direction in along[1:]:
        side = side - direction * side.dot(direction)
        side = side / np.linalg.norm(side)
        sides.append(side)
    sides = np.array(sides)
    return along, sides, np.cross(along, sides)


def tube(name, path, radius, material=None, sides=48, uv_scale=1.0):
    path = np.asarray(path, float)
    radius = np.broadcast_to(np.asarray(radius, float), (len(path),))
    _, across, up = frames(path)
    around = np.linspace(0, 2 * math.pi, sides, endpoint=False)
    ring = np.cos(around)[None, :, None] * across[:, None] + np.sin(around)[None, :, None] * up[:, None]
    grid = path[:, None] + ring * radius[:, None, None]
    length = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(path, axis=0), axis=1))])
    uv = np.stack(np.broadcast_arrays(around[None] / (2 * math.pi), length[:, None] * uv_scale), -1)
    return sheet(name, grid, material, uv=uv, closed=True)


def smooth_path(points, count=200, closed=False):
    """A Catmull-Rom curve through the points, evenly spaced by length."""
    points = np.asarray(points, float)
    if closed:
        points = np.concatenate([points[-1:], points, points[:2]])
    else:
        points = np.concatenate([[2 * points[0] - points[1]], points, [2 * points[-1] - points[-2]]])
    pieces = []
    for a, b, c, d in zip(points, points[1:], points[2:], points[3:]):
        t = np.linspace(0, 1, 64, endpoint=False)[:, None]
        pieces.append(0.5 * (2 * b + (c - a) * t + (2 * a - 5 * b + 4 * c - d) * t**2 + (3 * b - a - 3 * c + d) * t**3))
    dense = np.concatenate([*pieces, points[-2:-1]])
    length = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(dense, axis=0), axis=1))])
    even = np.linspace(0, length[-1], count)
    return np.stack([np.interp(even, length, dense[:, i]) for i in range(points.shape[1])], -1)


def ripples(x, y, size, seed=1, waves=40, rough=0.5):
    """Smooth random relief about 1 high, its broadest swells `size` across."""
    rng = np.random.default_rng(seed)
    total, weight = np.zeros(np.broadcast(x, y).shape), 0.0
    for _ in range(waves):
        octave = rng.uniform(0, 3.2)
        turn, strength = rng.uniform(0, 2 * math.pi), rough**octave
        k = 2 * math.pi / size * 2**octave
        total += strength * np.cos(k * (x * math.cos(turn) + y * math.sin(turn)) + rng.uniform(0, 2 * math.pi))
        weight += strength**2
    return total / math.sqrt(weight / 2) / 2


def strands(name, paths, radius, material):
    """Many thin round strands: threads, stray paper fibres, grass."""
    sizes = [len(p) for p in paths]
    data = bpy.data.hair_curves.new(name)
    data.add_curves(sizes)
    points = np.concatenate([np.asarray(p, np.float32) for p in paths])
    data.points.foreach_set("position", points.ravel())
    if np.ndim(radius) == 0:
        radius = np.full(len(points), radius)
    data.points.foreach_set("radius", np.asarray(radius, np.float32))
    data.materials.append(material)
    return link(bpy.data.objects.new(name, data))


def copies(name, source, places):
    """Light copies of one mesh. `places` are 4x4 matrices."""
    out = []
    for i, place in enumerate(places):
        thing = bpy.data.objects.new(f"{name}.{i:04}", source.data)
        thing.matrix_world = place
        out.append(link(thing))
    return out


def scatter(name, sources, places, seed=1):
    """Thousands of light copies, each of a mesh picked from `sources`.

    `places` has a row per copy: x, y, z, three angles and a size. The sources
    themselves disappear from the scene.
    """
    places = np.asarray(places, np.float32)
    data = bpy.data.meshes.new(name)
    data.vertices.add(len(places))
    data.vertices.foreach_set("co", places[:, :3].ravel())
    data.attributes.new("turn", "FLOAT_VECTOR", "POINT").data.foreach_set("vector", places[:, 3:6].ravel())
    data.attributes.new("size", "FLOAT", "POINT").data.foreach_set("value", places[:, 6])
    pick = np.random.default_rng(seed).integers(0, len(sources), len(places)).astype(np.int32)
    data.attributes.new("pick", "INT", "POINT").data.foreach_set("value", pick)
    kept = bpy.data.collections.new(f"{name} sources")
    for source in sources:
        for home in list(source.users_collection):
            home.objects.unlink(source)
        kept.objects.link(source)

    tree = bpy.data.node_groups.new(name, "GeometryNodeTree")
    for way in ("INPUT", "OUTPUT"):
        tree.interface.new_socket("Geometry", in_out=way, socket_type="NodeSocketGeometry")
    start, end = tree.nodes.new("NodeGroupInput"), tree.nodes.new("NodeGroupOutput")
    choice = tree.nodes.new("GeometryNodeCollectionInfo")
    choice.inputs["Collection"].default_value = kept
    choice.inputs["Separate Children"].default_value = choice.inputs["Reset Children"].default_value = True
    put = tree.nodes.new("GeometryNodeInstanceOnPoints")
    put.inputs["Pick Instance"].default_value = True
    tree.links.new(start.outputs[0], put.inputs["Points"])
    tree.links.new(choice.outputs[0], put.inputs["Instance"])
    for key, kind, socket in (("pick", "INT", "Instance Index"), ("turn", "FLOAT_VECTOR", "Rotation"), ("size", "FLOAT", "Scale")):
        read = tree.nodes.new("GeometryNodeInputNamedAttribute")
        read.data_type = kind
        read.inputs["Name"].default_value = key
        tree.links.new(next(s for s in read.outputs if s.enabled), put.inputs[socket])
    tree.links.new(put.outputs[0], end.inputs[0])
    thing = link(bpy.data.objects.new(name, data))
    thing.modifiers.new("Scatter", "NODES").node_group = tree
    return thing


class moved:
    """Everything made inside the block is moved together: `with moved(turn=30): ...`"""

    def __init__(self, at=(0, 0, 0), turn=0.0):
        self.matrix = Matrix.Translation(at) @ Matrix.Rotation(math.radians(turn), 4, "Z")

    def __enter__(self):
        self.before = set(bpy.data.objects)
        return self

    def __exit__(self, *_):
        bpy.context.view_layer.update()
        for thing in set(bpy.data.objects) - self.before:
            thing.matrix_world = self.matrix @ thing.matrix_world


def place(at=(0, 0, 0), turn=(0, 0, 0), scale=1.0):
    from mathutils import Euler

    size = scale if hasattr(scale, "__len__") else (scale,) * 3
    return Matrix.LocRotScale(Vector(at), Euler(turn), Vector(size))


# Materials


class Graph:
    """`g.noise(Scale=4)` adds a node; keyword names are its sockets, lower case ones its settings."""

    KINDS = {
        "noise": "ShaderNodeTexNoise", "voronoi": "ShaderNodeTexVoronoi", "wave": "ShaderNodeTexWave",
        "white": "ShaderNodeTexWhiteNoise", "image": "ShaderNodeTexImage", "coords": "ShaderNodeTexCoord",
        "mapping": "ShaderNodeMapping", "bump": "ShaderNodeBump", "attribute": "ShaderNodeAttribute",
        "diffuse": "ShaderNodeBsdfDiffuse", "translucent": "ShaderNodeBsdfTranslucent", "gloss": "ShaderNodeBsdfAnisotropic",
        "metal": "ShaderNodeBsdfMetallic", "principled": "ShaderNodeBsdfPrincipled", "glass": "ShaderNodeBsdfGlass",
        "clear": "ShaderNodeBsdfTransparent", "emission": "ShaderNodeEmission", "both": "ShaderNodeAddShader",
        "blend": "ShaderNodeMixShader", "light_path": "ShaderNodeLightPath", "object": "ShaderNodeObjectInfo",
        "geometry": "ShaderNodeNewGeometry", "facing": "ShaderNodeLayerWeight", "fresnel": "ShaderNodeFresnel",
        "tangent": "ShaderNodeTangent", "occlusion": "ShaderNodeAmbientOcclusion", "round": "ShaderNodeBevel",
        "scatter": "ShaderNodeVolumeScatter", "absorb": "ShaderNodeVolumeAbsorption", "sky": "ShaderNodeTexSky",
        "background": "ShaderNodeBackground", "split": "ShaderNodeSeparateXYZ", "join": "ShaderNodeCombineXYZ",
        "hsv": "ShaderNodeHueSaturation", "hair": "ShaderNodeHairInfo", "refraction": "ShaderNodeBsdfRefraction",
        "subsurface": "ShaderNodeSubsurfaceScattering", "displace": "ShaderNodeDisplacement",
        "blackbody": "ShaderNodeBlackbody", "sheen": "ShaderNodeBsdfSheen",
    }

    def __init__(self, tree):
        self.tree = tree
        tree.nodes.clear()

    def add(self, kind, **settings):
        node = self.tree.nodes.new(kind)
        for key, value in settings.items():
            if key in node.inputs:
                self.feed(node.inputs[key], value)
            else:
                setattr(node, key, value)
        return node

    def __getattr__(self, name):
        kind = Graph.KINDS[name]
        return lambda **settings: self.add(kind, **settings)

    def feed(self, socket, value):
        if isinstance(value, bpy.types.Node):
            value = value.outputs[0]
        if isinstance(value, bpy.types.NodeSocket):
            self.tree.links.new(value, socket)
        elif hasattr(value, "__len__") and len(value) == 3 and socket.type == "RGBA":
            socket.default_value = (*value, 1)
        else:
            socket.default_value = value

    def math(self, operation, *values, clamp=False):
        node = self.add("ShaderNodeMath", operation=operation, use_clamp=clamp)
        for socket, value in zip(node.inputs, values):
            self.feed(socket, value)
        return node.outputs[0]

    def vector(self, operation, *values):
        node = self.add("ShaderNodeVectorMath", operation=operation)
        sockets = [s for s in node.inputs if s.enabled]
        for socket, value in zip(sockets, values):
            self.feed(socket, value)
        return next(s for s in node.outputs if s.enabled)

    def times(self, a, b):
        return self.math("MULTIPLY", a, b)

    def plus(self, a, b):
        return self.math("ADD", a, b)

    def fit(self, value, low, high, to_low=0.0, to_high=1.0, smooth=False):
        """Rescales `low..high` to `to_low..to_high`, held at the ends."""
        node = self.add("ShaderNodeMapRange", interpolation_type="SMOOTHSTEP" if smooth else "LINEAR", clamp=True)
        for socket, number in zip(node.inputs, (value, low, high, to_low, to_high)):
            self.feed(socket, number)
        return node.outputs[0]

    def mix(self, a, b, amount, mode="MIX"):
        node = self.add("ShaderNodeMix", data_type="RGBA", blend_type=mode, clamp_factor=True)
        sockets = [s for s in node.inputs if s.enabled]
        for socket, value in zip(sockets, (amount, a, b)):
            self.feed(socket, value)
        return next(s for s in node.outputs if s.enabled)

    def ramp(self, value, stops, smooth=False):
        node = self.add("ShaderNodeValToRGB")
        ramp = node.color_ramp
        ramp.interpolation = "EASE" if smooth else "LINEAR"
        while len(ramp.elements) < len(stops):
            ramp.elements.new(0.5)
        for element, (position, colour) in zip(ramp.elements, stops):
            element.position = position
            element.color = (*(colour if hasattr(colour, "__len__") else (colour,) * 3), 1)
        self.feed(node.inputs[0], value)
        return node.outputs[0]

    def value(self, name):
        return self.attribute(attribute_name=name).outputs["Factor"]

    def picture(self, path, where, colour=False, **settings):
        image = bpy.data.images.load(str(path), check_existing=True)
        image.colorspace_settings.name = "sRGB" if colour else "Non-Color"
        return self.image(image=image, Vector=where, **settings).outputs["Color"]

    def surface(self, shader, displacement=None, volume=None):
        out = self.add("ShaderNodeOutputMaterial")
        if shader is not None:
            self.feed(out.inputs["Surface"], shader)
        if displacement is not None:
            self.feed(out.inputs["Displacement"], displacement)
        if volume is not None:
            self.feed(out.inputs["Volume"], volume)


def material(name):
    """Returns a new material and its graph."""
    new = bpy.data.materials.new(name)
    return new, Graph(new.node_tree)


def glow(name, colour, strength, unseen=False):
    """A light-emitting surface. `unseen` keeps it out of the picture but not out of reflections."""
    made, g = material(name)
    shader = g.emission(Color=colour, Strength=strength)
    if unseen:
        shader = g.blend(Factor=g.light_path().outputs["Is Camera Ray"])
        g.feed(shader.inputs[1], g.emission(Color=colour, Strength=strength))
        g.feed(shader.inputs[2], g.clear())
    g.surface(shader)
    return made


# Light


def area(name, at, towards, size, power, colour=(1, 1, 1), spread=180, shape="RECTANGLE", seen=False, mirrored=True):
    data = bpy.data.lights.new(name, "AREA")
    data.shape = shape
    data.size, data.size_y = size if hasattr(size, "__len__") else (size, size)
    data.energy, data.color, data.spread = power, colour, math.radians(spread)
    thing = link(bpy.data.objects.new(name, data))
    thing.location = at
    thing.rotation_euler = (Vector(towards) - Vector(at)).to_track_quat("-Z", "Y").to_euler()
    thing.visible_camera = seen
    thing.visible_glossy = mirrored
    return thing


def card(name, at, towards, size, bright, dim=0.0, colour=(1, 1, 1), roll=0.0):
    """A softbox for metal to look at: bright at its top edge, falling away to `dim` at its foot."""
    made, g = material(name)
    height = g.split(Vector=g.coords().outputs["UV"]).outputs["Y"]
    fall = g.fit(height, -size[1] / 2, size[1] / 2, 0, 1, smooth=True)
    g.surface(g.emission(Color=colour, Strength=g.plus(dim, g.times(g.times(fall, fall), bright - dim))))
    thing = plane(name, size[0], size[1], material=made)
    face = (Vector(towards) - Vector(at)).to_track_quat("Z", "Y").to_matrix().to_4x4()
    thing.matrix_world = Matrix.Translation(at) @ face @ Matrix.Rotation(math.radians(roll), 4, "Z")
    thing.visible_camera = False
    return thing


def sun(name, towards, strength, colour=(1, 1, 1), softness=0.53):
    data = bpy.data.lights.new(name, "SUN")
    data.energy, data.color, data.angle = strength, colour, math.radians(softness)
    thing = link(bpy.data.objects.new(name, data))
    thing.rotation_euler = Vector(towards).to_track_quat("-Z", "Y").to_euler()
    return thing


def reach(light, things, spare=False):
    """Lets a light fall only on `things`, or on everything but them."""
    kept = bpy.data.collections.new(f"{light.name} reach")
    for thing in things:
        kept.objects.link(thing)
    light.light_linking.receiver_collection = kept
    if spare:
        for held in kept.collection_objects:
            held.light_linking.link_state = "EXCLUDE"


def world(colour=(0, 0, 0), strength=1.0):
    made = bpy.data.worlds.new("World")
    bpy.context.scene.world = made
    g = Graph(made.node_tree)
    out = g.add("ShaderNodeOutputWorld")
    g.feed(out.inputs["Surface"], g.background(Color=colour, Strength=strength))
    return g, out


# Camera and film


def camera(at, towards, lens=50, focus=None, stop=None, size=(3, 2), roll=0.0, shift=(0, 0), sensor=36, blades=9, clip=(0.005, 500)):
    data = bpy.data.cameras.new("Camera")
    data.lens, data.sensor_width = lens, sensor
    data.sensor_fit = "HORIZONTAL" if size[0] >= size[1] else "VERTICAL"
    data.sensor_height = sensor
    data.shift_x, data.shift_y = shift
    data.clip_start, data.clip_end = clip
    if stop:
        data.dof.use_dof = True
        data.dof.focus_distance = (Vector(focus if focus is not None else towards) - Vector(at)).dot(
            (Vector(towards) - Vector(at)).normalized()
        )
        data.dof.aperture_fstop = stop
        data.dof.aperture_blades = blades
        data.dof.aperture_rotation = 0.3
    thing = link(bpy.data.objects.new("Camera", data))
    thing.location = at
    turn = (Vector(towards) - Vector(at)).to_track_quat("-Z", "Y").to_matrix().to_4x4()
    thing.matrix_world = Matrix.Translation(at) @ turn @ Matrix.Rotation(math.radians(roll), 4, "Z")
    bpy.context.scene.camera = thing
    return thing


def shoot(name, size, samples=1024, bounces=12, haze=False, clamp=12.0, blur=0.6, threshold=0.004):
    """Renders to a scene-linear file. A draft is a third of the size and a fraction of the samples."""
    scene = bpy.context.scene
    scale, share = {"draft": (0.4, 0.16), "proof": (0.75, 0.4), "final": (1.25, 1.0)}[QUALITY]
    render, cycles = scene.render, scene.cycles
    render.engine = "CYCLES"
    prefs = bpy.context.preferences.addons["cycles"].preferences
    prefs.compute_device_type = "OPTIX"
    prefs.get_devices()
    for device in prefs.devices:
        device.use = device.type == "OPTIX"
    if not any(d.use for d in prefs.devices):
        raise SystemExit("No OptiX card found")
    cycles.device = "GPU"
    render.resolution_x, render.resolution_y = (round(s * scale) for s in size)
    render.resolution_percentage = 100
    crop = os.environ.get("ARTWORK_CROP")
    if crop:
        render.use_border = render.use_crop_to_border = True
        render.border_min_x, render.border_max_x, render.border_min_y, render.border_max_y = (float(v) for v in crop.split(","))
    cycles.samples = max(48, round(samples * share))
    cycles.use_adaptive_sampling = True
    cycles.adaptive_threshold = threshold if QUALITY == "final" else 0.02
    cycles.adaptive_min_samples = 256 if QUALITY == "final" else 0
    cycles.use_denoising = True
    cycles.denoiser = "OPENIMAGEDENOISE"
    cycles.denoising_input_passes = "RGB_ALBEDO_NORMAL"
    cycles.denoising_prefilter = "ACCURATE"
    cycles.denoising_quality = "HIGH"
    cycles.denoising_use_gpu = True
    cycles.max_bounces = bounces
    cycles.diffuse_bounces = bounces
    cycles.glossy_bounces = 6
    cycles.transmission_bounces = 12
    cycles.transparent_max_bounces = 48
    cycles.volume_bounces = 2 if haze else 0
    cycles.sample_clamp_indirect = clamp
    cycles.blur_glossy = blur
    cycles.caustics_refractive = False
    cycles.filter_width = 1.4
    render.use_persistent_data = False
    settings = render.image_settings
    settings.file_format, settings.color_mode, settings.color_depth = "OPEN_EXR", "RGB", "16"
    settings.exr_codec = "ZIP"
    target = CACHE / "linear" / f"{name}.exr"
    target.parent.mkdir(parents=True, exist_ok=True)
    render.filepath = str(target)
    bpy.ops.render.render(write_still=True)
    _flatten(target)


def _flatten(target):
    """Leaves the picture as a plain array, so the finishing step needs no EXR reader."""
    import OpenImageIO as oiio

    pixels = oiio.ImageBuf(str(target)).get_pixels(oiio.FLOAT)[..., :3]
    np.save(target.with_suffix(".npy"), pixels.astype(np.float16))
    target.unlink()
    print(f"[artwork] {target.stem} {pixels.shape[1]}x{pixels.shape[0]}", flush=True)
