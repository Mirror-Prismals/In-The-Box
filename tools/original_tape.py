"""Blender 5, run with --background --python tools/original_tape.py.

Reletter the two gaffer strips and render both master plates. Then run
ultra_metal_variants.py to inherit the new tape in the four metal finishes.
Use -- --proof DIRECTORY to check the headers without saving the scenes.
"""
from pathlib import Path
import math
import sys

import bpy
from mathutils import Vector, Matrix
from mathutils.bvhtree import BVHTree

ROOT = Path(__file__).resolve().parents[1] / 'modules'
HY = ROOT / 'hyacinth/crates/hyacinth/assets'
CD = ROOT / 'ultra/color-distortion-vst3/assets'
MARK = 'Black marker · '

# Hand-lettered centerlines in cap-height units. Small variations in baseline
# and slant keep the same marker quality as the original five mesh letters.
GLYPHS = {
    'O': (.72, [[(.36,0),(.19,.04),(.07,.17),(.01,.37),(0,.59),(.05,.81),(.17,.95),
                 (.34,1),(.52,.96),(.66,.79),(.72,.54),(.70,.30),(.62,.12),(.49,.02),(.34,0)]]),
    'R': (.66, [[(0,1),(.01,.02),(.32,0),(.51,.03),(.62,.13),(.64,.26),(.59,.39),
                 (.45,.48),(.22,.52),(0,.52)],[(.26,.52),(.66,1)]]),
    'I': (.14, [[(.07,0),(.065,1)]]),
    'G': (.73, [[(.64,.13),(.52,.03),(.34,0),(.18,.05),(.06,.2),(0,.46),(.02,.69),
                 (.10,.87),(.25,.98),(.44,1),(.62,.93),(.71,.82),(.71,.55),(.40,.56)]]),
    'N': (.69, [[(0,1),(.01,0),(.68,1),(.69,0)]]),
    'A': (.78, [[(0,1),(.35,0),(.40,0),(.78,1)],[(.14,.65),(.64,.64)]]),
    'L': (.56, [[(.01,0),(0,1),(.56,.99)]]),
}


def letter(scene, tape, material, char, index, pen, z_offset):
    """Drape a round nib over the evaluated cloth, including its lifted ends."""
    verts, faces = [], []
    radius = .071
    for stroke in GLYPHS[char][1]:
        for a, b in zip(stroke, stroke[1:]):
            a, b = Vector(a), Vector(b)
            d = b - a
            steps = max(1, math.ceil(d.length * 18))
            across = Vector((-d.y, d.x)).normalized() * radius
            for i in range(steps + 1):
                v = a.lerp(b, i / steps)
                base = len(verts)
                verts.extend([pen(v - across), pen(v + across)])
                if i:
                    faces.append((base - 2, base - 1, base + 1, base))
        for point in stroke:
            base = len(verts)
            for n in range(10):
                angle = math.tau * n / 10
                verts.append(pen(Vector(point) + radius * Vector((math.cos(angle), math.sin(angle)))))
            faces.append(tuple(range(base + 9, base - 1, -1)))
    xyz = []
    for x, y in verts:
        hit = tape.ray_cast(Vector((x, y, 2)), Vector((0, 0, -1)))[0]
        if hit is None:
            raise ValueError(f'{char} extends past the tear')
        xyz.append((x, y, hit.z + z_offset))
    mesh = bpy.data.meshes.new(f'Ink {index} {char}')
    mesh.from_pydata(xyz, [], faces)
    mesh.materials.append(material)
    scene.collection.objects.link(bpy.data.objects.new(f'{MARK}{index} {char}', mesh))


def stamp(scene, hyacinth):
    # The orthographic camera sees 100 logical UI points per Blender unit.
    center = Vector((90, 44) if hyacinth else (720, 100))
    width, cap, degrees = (112, 13.3, 7) if hyacinth else (150, 17.3, -5)
    tape = next(o for o in scene.objects if 'gaffer tape · torn cloth' in o.name)
    old = [o for o in scene.objects if o.name.startswith(MARK)]
    material = old[0].data.materials[0]
    origin = Vector((720 - scene.camera.location.x * 100, 490 + scene.camera.location.y * 100))
    def world(p):
        v = (p - origin) / 100
        return Vector((v.x, -v.y))
    def point(v):
        return origin + Vector((v.x * 100, -v.y * 100))

    # Only refit the backing once. Subsequent runs can replace ink independently.
    rotation = Matrix.Rotation(math.radians(degrees), 2)
    if 'original_strip' not in tape:
        v = [tape.matrix_world @ vert.co for vert in tape.data.vertices]
        xy = [point(p) for p in v]
        direction = (xy[90] - xy[0]).normalized()
        angle = math.atan2(direction.y, direction.x)
        unrotate = Matrix.Rotation(-angle, 2)
        local = [unrotate @ p for p in xy]
        lo = Vector(tuple(min(p[i] for p in local) for i in (0, 1)))
        hi = Vector(tuple(max(p[i] for p in local) for i in (0, 1)))
        if (hi.x - lo.x) < 70 or (hi.y - lo.y) > 40:
            raise ValueError(f'Unexpected tape orientation {angle} {hi-lo}')
        for vert, p, q in zip(tape.data.vertices, local, v):
            u = p - (hi + lo) * .5
            u.x *= width / (hi.x - lo.x)
            v2 = world(center + rotation @ u)
            vert.co = (v2.x, v2.y, q.z)
        tape.matrix_world = Matrix.Identity(4)
        tape.data.update()
        tape['original_strip'] = True
    if not hyacinth:
        # The label occupies its original second line beneath the engraving.
        scene.objects['Instrument name'].location.x = scene.camera.location.x
    for obj in old:
        bpy.data.objects.remove(obj, do_unlink=True)
    bpy.context.view_layer.update()
    surface = BVHTree.FromObject(tape, bpy.context.evaluated_depsgraph_get())
    gap = .29
    cursor = -.5 * (sum(GLYPHS[c][0] for c in 'ORIGINAL') + gap * 7)
    for i, c in enumerate('ORIGINAL'):
        lean = (.01, -.025, .015, .015, -.01, .025, -.01, .035)[i]
        offset = (0, -.014, .014, -.018, .006, .019, -.006, -.015)[i]
        def pen(v):
            pos = Vector((cursor + v.x - lean * v.y, v.y - .5 + offset))
            pos.x += (5.0 if hyacinth else -8.0) / cap  # clear the folded corner
            return world(center + rotation @ (cap * pos))
        letter(scene, surface, material, c, i, pen, .00065)
        cursor += GLYPHS[c][0] + gap


def bake(path, png, hyacinth, proof):
    bpy.ops.wm.open_mainfile(filepath=str(path))
    scene = max(bpy.data.scenes, key=lambda s: s.render.resolution_x)
    bpy.context.window.scene = scene
    bpy.context.view_layer.update()
    stamp(scene, hyacinth)
    r = scene.render
    r.filepath = '//' + png
    if proof:
        r.use_border = r.use_crop_to_border = True
        r.border_min_x, r.border_max_x = (0, .25) if hyacinth else (.30, .72)
        r.border_min_y, r.border_max_y = .85, 1.
        scene.cycles.samples = 8
        r.filepath = str(proof / png)
    else:
        bpy.context.preferences.filepaths.save_version = 0
        bpy.ops.wm.save_as_mainfile(filepath=str(path))
    bpy.ops.render.render(write_still=True, scene=scene.name)


if __name__ == '__main__':
    args = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
    out = Path(args[args.index('--proof')+1]).resolve() if '--proof' in args else None
    if '--color-only' not in args:
        bake(HY / 'Hyacinth Ultra.blend', 'hyacinth-ultra-faceplate.png', True, out)
    bake(CD / 'Color Distortion Ultra.blend', 'ultra-wooden-panel.png', False, out)
