"""Render the common hardware controls and amplifier routing selectors in Blender."""
import bpy
from pathlib import Path
from mathutils import Matrix,Vector
root=Path(__file__).resolve().parent.parent/'assets/real-summer'
for stem,out in [('Real Summer Screens','faceplate-screens'),('Real Summer Class D Screens','faceplate-class-d-screens')]:
 bpy.ops.wm.open_mainfile(filepath=str(root/(stem+'.blend')))
 scene=bpy.context.scene;camera=scene.camera;objects=bpy.data.objects
 axes=camera.matrix_world.to_3x3();right,up,back=(axes@Vector(v) for v in [(1,0,0),(0,1,0),(0,0,1)])
 front=objects['Brand'].rotation_euler.to_matrix()@Vector((0,0,1));ppu=1200/camera.data.ortho_scale
 def point(x,y,ref):
  p=camera.matrix_world.translation+right*((x-600)/ppu)+up*((450-y)/ppu)
  return p+back*((ref-p).dot(front)/back.dot(front))
 # Reruns replace only the generated objects.
 for o in list(scene.objects):
  if o.name.startswith('Hardware '):bpy.data.objects.remove(o,do_unlink=True)
 template=[o for o in scene.objects if o.name.startswith('AUTO ')]
 for prefix in ['AUTO ','DELTA ','Trim link ','BYPASS ','Bypass ','Screen View ']:
  for o in scene.objects:
   if o.name.startswith(prefix):o.hide_render=True
 if 'Saturation bank engraving' in objects:objects['Saturation bank engraving'].hide_render=True
 def switch(name,label,x,y,width=1.):
  anchor=objects['AUTO brushed switch cap'].matrix_world.translation.copy();target=point(x,y,anchor)
  for o in template:
   matrix=o.matrix_world.copy();c=o.copy();c.data=o.data.copy();o.users_collection[0].objects.link(c);c.parent=None;c.matrix_world=Matrix.Translation(target-anchor)@matrix;c.name='Hardware '+name+' '+o.name;c.hide_render=False
   if 'button well' in o.name or 'switch cap' in o.name:c.scale.x*=width
   if 'engraving' in o.name:
    c.data.body=label;c.data.size*=.72 if len(label)>10 else .88 if len(label)>8 else 1.
    if width>2.0:c.matrix_world.translation+=right*(-75/ppu)
  return
 for name,label,x in [('Auto','AUTO GAIN',155),('Link','I/O LINK',390),('Catch','SOFT CLIPPER',625),('Delta','DELTA',860),('Bypass','BYPASS',1066)]:switch(name,label,x,755)
 # The amplifier's grouped switches are generated after the common controls.
 # Presets live in the separate header above the hardware.
 scene.render.engine='CYCLES';scene.cycles.device='CPU';scene.cycles.samples=48
 scene.render.threads_mode='FIXED';scene.render.threads=8
 bpy.context.preferences.filepaths.save_version=0
 bpy.ops.wm.save_as_mainfile(filepath=str(root/(stem+'.blend')),compress=True)
 scene.render.filepath=str(root/(out+'.png'));bpy.ops.render.render(write_still=True)
 glow=bpy.data.materials.new('Hardware red illuminated glass');glow.diffuse_color=(.8,.025,.004,1);glow.use_nodes=True
 bs=glow.node_tree.nodes.get('Principled BSDF');bs.inputs['Base Color'].default_value=(.65,.012,.002,1);bs.inputs['Emission Color'].default_value=(1,.015,.003,1);bs.inputs['Emission Strength'].default_value=2.5;bs.inputs['Roughness'].default_value=.22
 for o in scene.objects:
  if 'unlit glass LED' in o.name and not o.hide_render:
   o.data.materials.clear();o.data.materials.append(glow)
 scene.render.filepath=str(root/(out+'-on.png'));bpy.ops.render.render(write_still=True)

# Keep the dedicated amplifier switch scene as the final authoring step.
amp_script=Path(__file__).with_name('real_summer_amp_switches.py')
exec(compile(amp_script.read_text(),str(amp_script),'exec'))
