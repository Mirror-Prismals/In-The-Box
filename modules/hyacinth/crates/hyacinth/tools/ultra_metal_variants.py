"""Material-only Blender variants of the ORIGINAL Hyacinth Ultra profile.

Blender --background --python tools/ultra_metal_variants.py -- [--baseline] [soda moonshine snow katana]
The original .blend and PNG are read-only. Geometry, camera framing, panel layout,
light placement, and the separate original knob scene remain unchanged.
"""
import bpy
import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / 'assets' / 'Hyacinth Ultra.blend'
OUT = ROOT / 'assets' / 'engine_faces'
OUT.mkdir(parents=True, exist_ok=True)
FACE = 'Hyacinth Ultra · faceplate'
KNOB = 'Hyacinth Ultra · ceramic knob'
VARIANTS = {
    # sRGB paint swatches; rough, coated metal retains the original highlight shape.
    'soda': dict(chassis=(202, 107, 43), panel=(155, 67, 22), inlay=(181, 82, 26), tape=(242, 171, 104)),
    'moonshine': dict(chassis=(75, 135, 183), panel=(37, 87, 137), inlay=(43, 104, 165), tape=(147, 188, 224)),
    'snow': dict(chassis=(91, 105, 118), panel=(46, 57, 69), inlay=(64, 79, 94), tape=(152, 165, 176)),
    'katana': dict(chassis=(179, 170, 157), panel=(143, 134, 122), inlay=(160, 150, 136), tape=(209, 201, 188)),
}

def linear(rgb):
    def channel(v):
        v /= 255.
        return v / 12.92 if v <= .04045 else ((v + .055) / 1.055) ** 2.4
    return tuple(channel(float(v)) for v in rgb)

def color(name, rgb, metallic=None):
    material = bpy.data.materials[name]
    rgba = (*linear(rgb), 1.)
    material.diffuse_color = rgba
    shader = material.node_tree.nodes.get('Principled BSDF')
    shader.inputs['Base Color'].default_value = rgba
    if metallic is not None:
        shader.inputs['Metallic'].default_value = metallic
    # Preserve roughness, coat, noise microtexture, bump and all other nodes.

def tape(name, rgb):
    material = bpy.data.materials[name]
    base = linear(rgb)
    material.diffuse_color = (*base, 1.)
    # Keep the original woven fabric and torn-edge shading, recolor only RGB.
    for node in material.node_tree.nodes:
        if node.type == 'VALTORGB':
            for i, element in enumerate(node.color_ramp.elements):
                old = element.color[:]
                strength = .88 + .12 * i / max(1, len(node.color_ramp.elements) - 1)
                element.color = (*[min(1., c * strength) for c in base], old[3])

def structure():
    objects = []
    for obj in sorted(bpy.data.objects, key=lambda o: o.name):
        item = dict(name=obj.name, type=obj.type,
                    matrix=[list(row) for row in obj.matrix_world],
                    hide_render=obj.hide_render)
        if obj.type == 'MESH':
            item['vertices'] = [list(v.co) for v in obj.data.vertices]
            item['polygons'] = [list(p.vertices) for p in obj.data.polygons]
        if obj.type == 'CAMERA':
            item['camera'] = dict(type=obj.data.type, ortho_scale=obj.data.ortho_scale,
                                  lens=obj.data.lens)
        objects.append(item)
    return hashlib.sha256(json.dumps(objects, sort_keys=True).encode()).hexdigest()

def lights():
    return [(obj.name, obj.data.type, obj.data.energy, list(obj.data.color))
            for obj in sorted(bpy.data.objects, key=lambda obj: obj.name)
            if obj.type == 'LIGHT']

def surfaces():
    result = {}
    for material in bpy.data.materials:
        shader = material.node_tree.nodes.get('Principled BSDF') if material.node_tree else None
        if shader:
            result[material.name] = [shader.inputs[key].default_value
                                    for key in ('Roughness', 'Coat Weight', 'Coat Roughness')]
    return result

def prepare(scene, path):
    scene.render.engine = 'CYCLES'
    scene.cycles.device = 'CPU'
    scene.cycles.samples = 32
    scene.cycles.use_denoising = True
    scene.render.threads_mode = 'FIXED'
    scene.render.threads = 8
    scene.render.image_settings.file_format = 'PNG'
    scene.render.image_settings.color_mode = 'RGBA'
    scene.render.image_settings.color_depth = '8'
    scene.render.resolution_percentage = 100
    if scene.name == FACE:
        scene.render.resolution_x, scene.render.resolution_y = 2160, 1470
    # Knob stays at its original 384px square resolution and original camera.
    scene.render.filepath = str(path)

def render(name):
    bpy.ops.wm.open_mainfile(filepath=str(SOURCE))
    before = structure()
    original_lights, original_surfaces = lights(), surfaces()
    spec = VARIANTS[name]
    color('Dusty lavender ceramic · satin glaze', spec['chassis'], .48)
    color('Smoked lavender ceramic', spec['panel'], .40)
    color('Dusty lavender knob · ceramic inlay', spec['inlay'], .48)
    color('Warm champagne trim · soft patina', (224, 229, 232), .62)
    color('Ivory ceramic · satin glaze', (235, 239, 241), .26)
    color('Recessed champagne lip', (103, 112, 121), .46)
    color('Dark violet gasket', (24, 27, 30))
    tape('Gaffer · matte purple fabric', spec['tape'])
    tape('Gaffer · lilac adhesive', tuple(min(255, v + 15) for v in spec['tape']))
    # The visualizer's smoked glass and black marker remain exactly original.
    assert structure() == before, 'A geometry, visibility, or camera change escaped the material-only scope'
    scene = bpy.data.scenes[FACE]
    knob = bpy.data.scenes[KNOB]
    png = OUT / ('ultra-' + name + '.png')
    knob_png = OUT / ('ultra-knob-' + name + '.png')
    prepare(scene, png)
    prepare(knob, knob_png)
    bpy.context.window.scene = scene
    blend = OUT / ('ultra-' + name + '.blend')
    bpy.context.preferences.filepaths.save_version = 0
    bpy.ops.wm.save_as_mainfile(filepath=str(blend))
    bpy.ops.render.render(write_still=True, scene=FACE)
    bpy.ops.render.render(write_still=True, scene=KNOB)
    # Validate the actual editable deliverable after saving and rendering.
    bpy.ops.wm.open_mainfile(filepath=str(blend))
    assert structure() == before, 'Saved variant changed original geometry or cameras'
    assert lights() == original_lights, 'Saved variant changed original lighting'
    assert surfaces() == original_surfaces, 'Saved variant changed original roughness or coating'
    record = dict(name=name, source=str(SOURCE.name), source_sha256=hashlib.sha256(SOURCE.read_bytes()).hexdigest(),
                  structure_sha256=before, geometry_and_cameras_unchanged=True,
                  saved_scene_structure_verified=True, lighting_unchanged=True,
                  roughness_and_coat_unchanged=True, blender=bpy.app.version_string,
                  paint_srgb=spec, finish='coated satin metal',
                  faceplate=dict(file=png.name, width=2160, height=1470, sha256=hashlib.sha256(png.read_bytes()).hexdigest()),
                  knob=dict(file=knob_png.name, width=384, height=384, sha256=hashlib.sha256(knob_png.read_bytes()).hexdigest()))
    (OUT / ('ultra-' + name + '.json')).write_text(json.dumps(record, indent=2) + '\n')
    print('ULTRA_METAL_DONE', name, png, flush=True)

def baseline():
    bpy.ops.wm.open_mainfile(filepath=str(SOURCE))
    scene=bpy.data.scenes[FACE]
    prepare(scene, Path('/tmp/hyacinth-ultra-original-profile.png'))
    bpy.ops.render.render(write_still=True, scene=FACE)
    print('ULTRA_ORIGINAL_PROFILE_DONE', flush=True)

def manifest():
    records = []
    for name in VARIANTS:
        path = OUT / ('ultra-' + name + '.json')
        if path.exists():
            records.append(json.loads(path.read_text()))
    data = dict(generator='../../tools/ultra_metal_variants.py',
                source='../Hyacinth Ultra.blend',
                source_sha256=hashlib.sha256(SOURCE.read_bytes()).hexdigest(),
                original_faceplate_sha256=hashlib.sha256((ROOT / 'assets' / 'hyacinth-ultra-faceplate.png').read_bytes()).hexdigest(),
                profile=dict(logical_width=1440, logical_height=980,
                             rendered_width=2160, rendered_height=1470),
                scope='Material-only original Hyacinth Ultra variants; original geometry, cameras, light placement, roughness and coat are retained.',
                blender=bpy.app.version_string, variants=records)
    (OUT / 'ultra-metal-manifest.json').write_text(json.dumps(data, indent=2) + '\n')

args = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
if '--baseline' in args:
    baseline()
    args.remove('--baseline')
for name in args or list(VARIANTS):
    if name not in VARIANTS:
        raise ValueError(name)
    render(name)
manifest()
