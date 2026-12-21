"""Bake separately named Real Summer layouts; preserve original scene/artwork."""
from pathlib import Path
import bpy
from mathutils import Matrix, Vector
scene=bpy.context.scene;camera=scene.camera;objects=bpy.data.objects
assets=Path(__file__).resolve().parent.parent/'assets'/'real-summer'
pixels_per_unit=1200/camera.data.ortho_scale
axes=camera.matrix_world.to_3x3();right,up,backwards=(axes@Vector(v) for v in ((1,0,0),(0,1,0),(0,0,1)))
front=objects['Brand'].rotation_euler.to_matrix()@Vector((0,0,1));plate_height=objects['Brand'].matrix_world.translation

def point(x,y,reference):
 p=camera.matrix_world.translation.copy()+right*((x-600)/pixels_per_unit)+up*((450-y)/pixels_per_unit)
 return p+backwards*((reference-p).dot(front)/backwards.dot(front))
def move(prefix,anchor,x,y):
 ref=objects[anchor].matrix_world.translation;delta=point(x,y,ref)-ref
 for o in scene.objects:
  if o.name.startswith(prefix):o.matrix_world=Matrix.Translation(delta)@o.matrix_world

def clone(prefix,new):
 for o in list(scene.objects):
  if o.name.startswith(prefix):
   c=o.copy();c.data=o.data.copy();o.users_collection[0].objects.link(c);c.name=o.name.replace(prefix,new,1);c.hide_render=False
clone('Clean ','Class D ');objects['Class D button engraving'].data.body='CLASS D'
for name,x in [('Tape',427.5),('Transformer',542.5),('Clean',657.5),('Class D',772.5)]:move(name+' ',name+' brushed switch cap',x,404)
# Remove only this deck's analog meter assemblies; the original .blend remains.
for o in scene.objects:
 if 'VU' in o.name or o.name.startswith('Needle spindle bearing'):o.hide_render=True
for name,label,x in [('Screen View','SCREEN VIEW',600.)]:
 clone('Clean ',name+' ')
 move(name+' ',name+' brushed switch cap',x,465)
 objects[name+' button engraving'].data.body=label
scene.render.filepath=str(assets/'faceplate-screens.png');bpy.context.preferences.filepaths.save_version=0
bpy.ops.wm.save_as_mainfile(filepath=str(assets/'Real Summer Screens.blend'),compress=True)
bpy.ops.render.render(write_still=True)
for key,value in [('DRIVE','GAIN'),('BIAS','BASS'),('COLOR','MID'),('MIX','TREBLE')]:objects[key+' engraved caption'].data.body=value
for prefix in ['SPEED ','MATERIAL ','TEMP ','AUTO ','DELTA ','Trim link ']:
 for o in scene.objects:
  if o.name.startswith(prefix):o.hide_render=True
for name,label,x in [('AmpMix','MIX',210),('Feedback','FEEDBACK',380),('Stiffness','STIFFNESS',550),('Recovery','RECOVERY',720),('BassCut','BASS CUT',890)]:
 clone('TEMP ',name+' ');move(name+' ',name+' charcoal metal cap',x,688.5);objects[name+' engraved caption'].data.body=label
scene.render.filepath=str(assets/'faceplate-class-d-screens.png')
bpy.ops.wm.save_as_mainfile(filepath=str(assets/'Real Summer Class D Screens.blend'),compress=True)
bpy.ops.render.render(write_still=True)
