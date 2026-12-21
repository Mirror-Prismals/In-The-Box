"""Blender hardware: one amplifier Config switch; response controls remain hidden."""
from pathlib import Path
import bpy
from mathutils import Matrix,Vector
root=Path(__file__).resolve().parent.parent/'assets/real-summer'
bpy.ops.wm.open_mainfile(filepath=str(root/'Real Summer Class D Screens.blend'))
scene=bpy.context.scene;objects=bpy.data.objects;camera=scene.camera
axes=camera.matrix_world.to_3x3();right,up,back=(axes@Vector(v) for v in [(1,0,0),(0,1,0),(0,0,1)])
front=objects['Brand'].rotation_euler.to_matrix()@Vector((0,0,1));ppu=1200/camera.data.ortho_scale

def point(x,y,ref):
 p=camera.matrix_world.translation+right*((x-600)/ppu)+up*((450-y)/ppu)
 return p+back*((ref-p).dot(front)/back.dot(front))
for o in scene.objects:
 if o.name.startswith(('Feedback ','Stiffness ','Recovery ')):o.hide_render=True
for o in list(scene.objects):
 if o.name.startswith(('Hardware Config','Hardware Response')):bpy.data.objects.remove(o,do_unlink=True)
template=[o for o in scene.objects if o.name.startswith('AUTO ')]
led_template=objects['AUTO unlit glass LED'];socket_template=objects['AUTO LED chrome socket'];text_template=objects['AUTO button engraving']
unlit=led_template.data.materials[0]
glow=bpy.data.materials.new('Amp switch red indicator');glow.use_nodes=True
bs=glow.node_tree.nodes.get('Principled BSDF');bs.inputs['Base Color'].default_value=(.65,.012,.002,1);bs.inputs['Emission Color'].default_value=(1,.015,.003,1);bs.inputs['Emission Strength'].default_value=2.5;bs.inputs['Roughness'].default_value=.22
pairs=[]
def copy(o,name):
 c=o.copy();c.data=o.data.copy();o.users_collection[0].objects.link(c);c.parent=None;c.name=name;c.hide_render=False;return c

def center(obj):
 return sum((obj.matrix_world@Vector(c) for c in obj.bound_box),Vector())/8

def place(obj,x,y):
 bpy.context.view_layer.update();ref=center(obj)
 obj.matrix_world=Matrix.Translation(point(x,y,ref)-ref)@obj.matrix_world

def switch(name,label,left_label,right_label,x,y):
 anchor=objects['AUTO brushed switch cap'].matrix_world.translation.copy();target=point(x,y,anchor)
 for o in template:
  if 'LED' in o.name:continue
  c=copy(o,'Hardware '+name+' '+o.name);c.matrix_world=Matrix.Translation(target-anchor)@o.matrix_world
  if 'button well' in o.name or 'switch cap' in o.name:c.scale.x*=2.15
  if c.type=='FONT':c.data.body=label;c.data.size*=.86;place(c,x,y)
 leds=[]
 for i,sign in enumerate([-1,1]):
  for source,kind in [(socket_template,'socket'),(led_template,'indicator')]:
   c=copy(source,f'Hardware {name} state {i} {kind}');c.matrix_world=source.matrix_world.copy();place(c,x+sign*98,y)
   if kind=='indicator':c.data.materials.clear();c.data.materials.append(unlit);leds.append(c)
  c=copy(text_template,f'Hardware {name} state {i} label');c.matrix_world=text_template.matrix_world.copy();c.data.body=[left_label,right_label][i];c.data.size*=.85;place(c,x+sign*72,y)
 pairs.append(leds)
switch('Config','CONFIG','A','B',600,465)
scene.render.engine='CYCLES';scene.cycles.device='CPU';scene.cycles.samples=48
scene.render.threads_mode='FIXED';scene.render.threads=8
bpy.context.preferences.filepaths.save_version=0
bpy.ops.wm.save_as_mainfile(filepath=str(root/'Real Summer Class D Screens.blend'),compress=True)
def render(name):scene.render.filepath=str(root/name);bpy.ops.render.render(write_still=True)
render('faceplate-class-d-screens.png')
for a,b in pairs:a.data.materials[0]=glow
render('faceplate-class-d-screens-a.png')
for a,b in pairs:a.data.materials[0]=unlit;b.data.materials[0]=glow
for o in scene.objects:
 if 'unlit glass LED' in o.name and not o.hide_render:o.data.materials.clear();o.data.materials.append(glow)
render('faceplate-class-d-screens-on.png')
