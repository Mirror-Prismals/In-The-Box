"""Adapt the original RealTape.blend and bake the full Real Summer faceplate.

Open the original with Blender, then run this script with --python. To rebake
after editing Real Summer.blend, render that scene directly to faceplate.png.
"""

from pathlib import Path

import bpy
from bpy_extras.object_utils import world_to_camera_view
from mathutils import Matrix, Vector


scene = bpy.context.scene
camera = scene.camera
assets = Path(__file__).resolve().parent.parent / "assets" / "real-summer"
objects = bpy.data.objects
width, height = 1200, 900
pixels_per_unit = width / camera.data.ortho_scale
axes = camera.matrix_world.to_3x3()
right, up, backwards = (axes @ Vector(v) for v in ((1, 0, 0), (0, 1, 0), (0, 0, 1)))
front = objects["Brand"].rotation_euler.to_matrix() @ Vector((0, 0, 1))
plate_height = objects["Brand"].matrix_world.translation

# The cabinet's original camera and the faceplate angle are also used for each
# new piece, so projected control positions agree with the plugin hit targets.
def surface_point(x, y, reference=plate_height):
    point = camera.matrix_world.translation.copy()
    point += right * ((x - width / 2) / pixels_per_unit)
    point += up * ((height / 2 - y) / pixels_per_unit)
    return point + backwards * ((reference - point).dot(front) / backwards.dot(front))


def projected(point):
    position = world_to_camera_view(scene, camera, point)
    return round(position.x * width, 2), round((1 - position.y) * height, 2)


def clone(source, name, matrix):
    copy = source.copy()
    copy.data = source.data.copy()
    source.users_collection[0].objects.link(copy)
    copy.name = name
    copy.matrix_world = matrix
    return copy


def relocate(prefix, anchor_name, new_prefix, center, height_delta=0.0):
    anchor = objects[anchor_name]
    reference = anchor.matrix_world.translation + front * height_delta
    shift = Matrix.Translation(surface_point(*center, reference) - anchor.matrix_world.translation)
    return {
        source.name: clone(source, source.name.replace(prefix, new_prefix, 1), shift @ source.matrix_world)
        for source in list(scene.objects)
        if source.name.startswith(prefix)
    }


def label(template, name, body, x, y, *, depth=0.0, size=None, material=None):
    source = objects[template]
    matrix = source.matrix_world.copy()
    matrix.translation = surface_point(x, y, plate_height + front * depth)
    copy = clone(source, name, matrix)
    copy.data.body = body
    copy.data.align_x = "CENTER"
    if size:
        copy.data.size = size
    if material:
        copy.data.materials[0] = bpy.data.materials[material]
    return copy


def switch(name, engraving, center, depth=0.0):
    group = relocate("AUTO ", "AUTO brushed switch cap", name + " ", center, depth)
    group["AUTO button engraving"].data.body = engraving
    return group


objects["Brand"].data.body = "R E A L  S U M M E R"
objects["Serial engraving"].data.body = "DUAL MAGNETICS  /  TRUE PEAK"
objects["VU source name.001"].data.body = "OUTPUT"
objects["COLOR engraved caption"].data.body = "COLOR / TONE"

# Existing hardware remains visible. Refit the former tape-head bank with
# machined pushbuttons and repurpose the two existing displays in the plugin.
for source in list(scene.objects):
    if source.name.startswith(("LED head lens", "Head bank legend")):
        source.hide_render = True
        source.hide_set(True)

bank_source = objects["Digital head bank"]
bpy.context.view_layer.update()
bank_surface = max((bank_source.matrix_world @ Vector(p) for p in bank_source.bound_box), key=lambda p: p.dot(front))
auto_surface = objects["AUTO recessed button well"].matrix_world.translation
bank_raised = (bank_surface - auto_surface).dot(front) + 0.027
for name, x in (("Tape", 485), ("Transformer", 600), ("Clean", 715)):
    switch(name, name.upper(), (x, 404), bank_raised)

label("AUTO button engraving", "Saturation bank engraving", "S A T U R A T I O N", 600, 352, depth=0.005, size=0.12)
switch("Trim link", "I/O LINK", (464, 705))

# The limiter gets its own milled center panel. The screws and red anodized
# switches use the materials and geometry of the original hardware.
meter_panel_matrix = bank_source.matrix_world.copy()
meter_panel_matrix.translation = surface_point(600, 227, bank_source.matrix_world.translation)
meter_panel_matrix = meter_panel_matrix @ Matrix.Diagonal((0.48, 2.90, 1.0, 1.0))
limiter_panel = clone(bank_source, "True-peak instrument housing", meter_panel_matrix)
bpy.context.view_layer.update()
front_housing = max((limiter_panel.matrix_world @ Vector(p) for p in limiter_panel.bound_box), key=lambda p: p.dot(front))
front_depth = (front_housing - plate_height).dot(front)
switch("Limiter", "TRUE PEAK", (600, 157), bank_raised)
for name, x in (("Ceiling", 551), ("Release", 649)):
    profile = objects["PROFILE charcoal metal cap"]
    group = relocate("PROFILE ", profile.name, name + " ", (x, 228), bank_raised)
    group["PROFILE recessed numeric window"].scale.x *= 0.76
    engraving = group["PROFILE engraved caption"].data
    engraving.body = name.upper()
    engraving.materials[0] = bpy.data.materials["Display subdued labels"]
    # Brushed rings, face, and original tick marks are still from the deck.
    for obj in group.values():
        if obj.type == "CURVE":
            obj.data.materials[0] = bpy.data.materials["Display subdued labels"]

for source in list(scene.objects):
    if source.name.startswith("PROFILE "):
        source.hide_render = True
        source.hide_set(True)

label("AUTO button engraving", "Gain reduction engraving", "GAIN REDUCTION", 600, 291, depth=front_depth + 0.009, size=0.115, material="Display subdued labels")
meter_source = objects["LED head lens"]
for index in range(13):
    meter_matrix = meter_source.matrix_world.copy()
    meter_matrix.translation = surface_point(535 + index * 10.8, 309, front_housing + front * 0.008)
    meter_matrix = meter_matrix @ Matrix.Diagonal((0.29, 0.65, 1.0, 1.0))
    segment = clone(meter_source, f"True peak meter segment {index + 1:02}", meter_matrix)
    segment.data.materials[0] = bpy.data.materials["Smoked instrument glass"]
    segment.hide_render = False
    segment.hide_set(False)

bpy.context.view_layer.update()
for name in ("Tape", "Transformer", "Clean", "Trim link", "Limiter"):
    for part in ("brushed switch cap", "unlit glass LED"):
        obj = objects[f"{name} {part}"]
        print(obj.name, projected(obj.matrix_world.translation), flush=True)
for name in ("Ceiling", "Release"):
    for part in ("charcoal metal cap", "recessed numeric window", "engraved caption"):
        obj = objects[f"{name} {part}"]
        print(obj.name, projected(obj.matrix_world.translation), flush=True)
scene.render.filepath = "//faceplate.png"
bpy.context.preferences.filepaths.save_version = 0
bpy.ops.wm.save_as_mainfile(filepath=str(assets / "Real Summer.blend"), compress=True)
bpy.ops.render.render(write_still=True)
