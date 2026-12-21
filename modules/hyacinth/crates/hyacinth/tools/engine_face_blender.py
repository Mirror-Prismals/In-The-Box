"""Reproducible, baked Blender artwork for the Hyacinth engine faces.
Usage: Blender -b -t 6 --python tools/engine_face_blender.py -- [soda snowflake snow_enclosure katana pipe]
No runtime renderer is required; all PNGs have transparent backgrounds.
"""
import bpy, math, random, sys
from pathlib import Path
from mathutils import Vector
ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/'assets'/'engine_faces'
OUT.mkdir(parents=True,exist_ok=True)

def mat(name,color,metal=0,rough=.3,trans=0,emission=0):
 m=bpy.data.materials.new(name);m.diffuse_color=(*color,1);m.use_nodes=True
 p=m.node_tree.nodes.get('Principled BSDF');p.inputs['Base Color'].default_value=(*color,1);p.inputs['Metallic'].default_value=metal;p.inputs['Roughness'].default_value=rough
 p.inputs['Transmission Weight'].default_value=trans;p.inputs['IOR'].default_value=1.46;p.inputs['Coat Weight'].default_value=.25;p.inputs['Coat Roughness'].default_value=.18
 if emission:p.inputs['Emission Color'].default_value=(*color,1);p.inputs['Emission Strength'].default_value=emission
 return m

def mesh(name,verts,faces,material,smooth=False):
 me=bpy.data.meshes.new(name);me.from_pydata(verts,[],faces);me.update();o=bpy.data.objects.new(name,me);bpy.context.collection.objects.link(o);o.data.materials.append(material)
 if smooth:
  for p in me.polygons:p.use_smooth=True
 return o

def bevel(o,width=.03,segments=3):
 mod=o.modifiers.new('Machined edge radius','BEVEL');mod.width=width;mod.segments=segments
 mod=o.modifiers.new('Weighted product normals','WEIGHTED_NORMAL');mod.keep_sharp=True
 return o

def cube(name,loc,scale,material,rounding=0):
 bpy.ops.mesh.primitive_cube_add(size=1,location=loc);o=bpy.context.object;o.name=name;o.dimensions=scale;bpy.ops.object.transform_apply(location=False,rotation=False,scale=True);o.data.materials.append(material)
 if rounding:bevel(o,rounding,5)
 return o

def uv(name,loc,radius,material):
 bpy.ops.mesh.primitive_uv_sphere_add(segments=48,ring_count=24,radius=radius,location=loc);o=bpy.context.object;o.name=name;o.data.materials.append(material)
 for p in o.data.polygons:p.use_smooth=True
 return o

def torus(name,loc,major,minor,material):
 bpy.ops.mesh.primitive_torus_add(major_segments=128,minor_segments=16,location=loc,major_radius=major,minor_radius=minor);o=bpy.context.object;o.name=name;o.data.materials.append(material)
 for p in o.data.polygons:p.use_smooth=True
 return o

def cylinder(name,loc,radius,depth,material,vertices=128):
 bpy.ops.mesh.primitive_cylinder_add(vertices=vertices,radius=radius,depth=depth,location=loc);o=bpy.context.object;o.name=name;o.data.materials.append(material);bevel(o,.012,3)
 return o

def lathe(name,profile,material,segments=160):
 verts=[(r*math.cos(a*math.tau/segments),r*math.sin(a*math.tau/segments),z) for r,z in profile for a in range(segments)]
 faces=[]
 for j in range(len(profile)-1):
  for i in range(segments):n=(i+1)%segments;faces.append((j*segments+i,j*segments+n,(j+1)*segments+n,(j+1)*segments+i))
 return mesh(name,verts,faces,material,True)

def label(text,loc,size,material,rotation=(math.pi/2,0,0),align='CENTER'):
 curve=bpy.data.curves.new(text,'FONT');curve.body=text;curve.align_x=align;curve.align_y='CENTER';curve.size=size;curve.extrude=.0006;curve.bevel_depth=.0005;curve.bevel_resolution=2;curve.resolution_u=16
 font=Path('/System/Library/Fonts/Supplemental/Arial Bold.ttf')
 if font.exists():curve.font=bpy.data.fonts.load(str(font))
 o=bpy.data.objects.new(text,curve);bpy.context.collection.objects.link(o);o.location=loc;o.rotation_euler=rotation;o.data.materials.append(material);return o

def aim(o,target):o.rotation_euler=(Vector(target)-o.location).to_track_quat('-Z','Y').to_euler()
def area(name,loc,power,color,size,target=(0,0,0),shape='DISK',size_y=None):
 bpy.ops.object.light_add(type='AREA',location=loc);o=bpy.context.object;o.name=name;o.data.energy=power;o.data.color=color;o.data.shape=shape;o.data.size=size
 if shape=='RECTANGLE':o.data.size_y=size_y or size
 aim(o,target);return o

def setup(name,size=(1000,700),camera=(6,-12,6),target=(0,0,1.8),ortho=7.2):
 bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
 scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=64;scene.cycles.use_denoising=True;scene.render.resolution_x=size[0];scene.render.resolution_y=size[1];scene.render.resolution_percentage=100
 scene.render.film_transparent=True;scene.render.image_settings.file_format='PNG';scene.render.image_settings.color_mode='RGBA';scene.render.image_settings.color_depth='8';scene.render.filepath=str(OUT/f'{name}.png')
 scene.world.use_nodes=True;scene.world.node_tree.nodes['Background'].inputs[0].default_value=(.26,.29,.34,1);scene.world.node_tree.nodes['Background'].inputs[1].default_value=.5
 scene.view_settings.view_transform='AgX';scene.view_settings.look='AgX - Medium High Contrast';scene.view_settings.exposure=.25
 bpy.ops.object.camera_add(location=camera);cam=bpy.context.object;cam.name='Product camera';cam.data.type='ORTHO';cam.data.ortho_scale=ortho;cam.data.lens=50;aim(cam,target);scene.camera=cam
 area('Warm key softbox',(-4,-6,8),1000,(1.,.91,.8),5,target,shape='RECTANGLE',size_y=7)
 area('Cool silver rim',(5,2,7),1400,(.77,.85,1.),3.5,target,shape='RECTANGLE',size_y=6)
 area('Long white reflection',(-5,3,2),700,(1.,1.,1.),2,target,shape='RECTANGLE',size_y=6)
 area('Front fill',(1,-7,3),180,(1.,.96,.9),4,target)
 return scene

def save_render(name):
 bpy.ops.wm.save_as_mainfile(filepath=str(OUT/f'{name}.blend'))
 bpy.ops.render.render(write_still=True)
 print('ENGINE_ART_DONE',name,OUT/f'{name}.png',flush=True)

def soda():
 setup('soda',camera=(4,-12,6.5),target=(0,0,1.9),ortho=6.8)
 silver=mat('Brushed aluminum',(.68,.72,.76),.95,.23);dark=mat('Recessed aluminum',(.16,.19,.22),.9,.32)
 orange=mat('Tangerine enamel',(.95,.175,.015),.12,.26);cream=mat('Warm white enamel',(.94,.925,.88),.06,.3);ink=mat('Deep orange lettering',(.72,.055,.008),.1,.29)
 body=lathe('Drawn aluminum can',[(.85,.0),(.93,.035),(1.015,.12),(1.065,.27),(1.075,.43),(1.075,3.5),(1.06,3.62),(.995,3.76),(.945,3.82),(.945,3.88)],silver)
 lathe('Orange lower label',[(1.078,.35),(1.078,2.03)],orange)
 lathe('White upper enamel',[(1.079,2.035),(1.079,3.55)],cream)
 lathe('Lower white pinstripe',[(1.08,.53),(1.08,.555)],cream)
 lathe('Upper orange pinstripe',[(1.081,3.31),(1.081,3.35)],orange)
 torus('Top rolled seam',(0,0,3.87),.946,.044,silver);torus('Bottom rolled seam',(0,0,.095),.925,.035,silver)
 cylinder('Lid recessed center',(0,0,3.85),.90,.035,silver)
 torus('Lid engraved channel',(0,0,3.88),.79,.012,dark)
 opening=uv('Opened drinking aperture',(0,-.38,3.885),.29,dark);opening.scale=(1,.65,.012)
 # Pull tab as a rounded metal loop, with a genuinely open center.
 tab=torus('Pull tab loop',(0,.08,3.925),.24,.071,silver);tab.scale=(.72,1.3,.38)
 cube('Pull tab bridge',(0,.26,3.924),(.21,.24,.035),silver,.035)
 cylinder('Tab rivet',(0,.31,3.95),.076,.035,silver,64)
 # Tangent front lettering is backed by a clean front label island, raised .01m.
 label('SODA',(0,-1.084,1.49),.58,cream)
 label('HYACINTH',(0,-1.083,2.72),.19,ink)
 label('BUBBLE FIELD',(0,-1.085,2.39),.105,ink)
 label('PRESSURE / FLOW',(0,-1.085,.91),.095,cream)
 label('330  /  REAL-TIME',(0,-1.085,.72),.067,cream)
 # Short ruled dosage ticks give the can a precise instrument character.
 for i in range(9):
  z=.86+i*.205
  cube('Calibration mark %02d'%i,(.76,-.771,z),(.09 if i%2 else .15,.006,.012),cream if z<2 else orange)
 glass=mat('Bubble film',(.82,.93,1.),.03,.06,.72)
 rng=random.Random(211)
 for i,(x,y,z,r)in enumerate([(-1.65,-.1,1.1,.27),(-1.42,.3,2.78,.17),(1.55,.1,2.36,.36),(1.34,-.25,.66,.15),(1.88,.5,3.24,.20),(-1.82,.7,3.65,.105),(-1.4,-.4,.35,.09)]):uv('Suspended bubble %02d'%i,(x,y,z),r,glass)
 # Give each can object a restrained product pose, without disturbing lights/camera.
 bpy.ops.object.empty_add(type='PLAIN_AXES',location=(0,0,1.9));rig=bpy.context.object;rig.name='Can pose'
 for o in list(bpy.context.scene.objects):
  if o.type in {'MESH','FONT'} and not o.name.startswith('Suspended bubble'):
   world=o.matrix_world.copy();o.parent=rig;o.matrix_world=world
 rig.rotation_euler=(math.radians(-4),math.radians(-8),math.radians(-4))
 save_render('soda')

def crystal_arm(name,a,length,width,material,start=.15,depth=.21):
 # Hexagonal spear section with a raised facet ridge and pointed end.
 end=start+length;w=width
 local=[(start,-w,0),(end-.22,-w*.55,0),(end,0,0),(end-.22,w*.55,0),(start,w,0),(start,0,depth),(end-.22,0,depth*.65),(start,0,-depth*.55),(end-.22,0,-depth*.35)]
 verts=[(x*math.cos(a)-y*math.sin(a),x*math.sin(a)+y*math.cos(a),z)for x,y,z in local]
 faces=[(0,1,6,5),(1,2,6),(2,3,6),(3,4,5,6),(4,0,5),(0,7,8,1),(1,8,2),(2,8,3),(3,8,7,4),(4,7,0)]
 return bevel(mesh(name,verts,faces,material),.012,2)

def snowflake():
 setup('snowflake',size=(800,800),camera=(0,-5,13),target=(0,0,0),ortho=7.6)
 red=mat('Ruby red crystal',(.32,.002,.014),.24,.11,.24);redlight=mat('Crimson facets',(.48,.003,.022),.18,.15,.20)
 # Raised hexagonal hub, not a flat graphic.
 vertices=[(0,0,.39)]+[(.59*math.cos(i*math.tau/6),.59*math.sin(i*math.tau/6),.12)for i in range(6)]+[(0,0,-.16)]
 faces=[(0,i+1,(i+1)%6+1)for i in range(6)]+[(7,(i+1)%6+1,i+1)for i in range(6)]
 mesh('Hexagonal ruby nucleus',vertices,faces,red)
 for j in range(6):
  a=j*math.tau/6
  crystal_arm('Primary crystal arm %d'%j,a,2.5,.135,red,start=.20,depth=.27)
  for radial,branchlen,branchwidth in [(1.12,.78,.105),(1.77,.54,.08)]:
   for sign in [-1,1]:
    arm=crystal_arm('Sixfold branch %d %.2f %d'%(j,radial,sign),a+sign*math.pi/3,branchlen,branchwidth,redlight,start=0,depth=.17)
    arm.location=(radial*math.cos(a),radial*math.sin(a),.015)
 save_render('snowflake')

def enclosure():
 setup('snow_enclosure',size=(800,800),camera=(0,-5,13),target=(0,0,-.15),ortho=7.6)
 gray=mat('Ceramic gray enclosure',(.43,.46,.49),.5,.32);light=mat('Satin titanium lip',(.66,.68,.71),.82,.26);dark=mat('Containment interior',(.055,.065,.078),.3,.44);red=mat('Ruby containment emission',(.7,.009,.04),.3,.24,emission=1.5)
 cube('Soft square enclosure',(0,0,-.33),(6.8,6.8,.65),gray,.28)
 # Circular basin hides the square's top face under a dark, raised inset.
 cylinder('Dark energy well',(0,0,.035),3.02,.08,dark)
 torus('Machined outer containment ring',(0,0,.10),3.04,.105,light)
 torus('Ruby energy seal',(0,0,.116),2.85,.018,red)
 torus('Inner trim ring',(0,0,.079),2.68,.025,gray)
 for x in [-2.85,2.85]:
  for y in [-2.85,2.85]:
   cylinder('Recessed corner fastener',(x,y,.02),.095,.025,dark,48)
   cube('Fastener slot',(x,y,.038),(.11,.022,.006),light,.004)
 for j in range(24):
  a=j*math.tau/24;mark=cube('Containment index %02d'%j,(3.26*math.cos(a),3.26*math.sin(a),.011),(.085,.015,.008),light);mark.rotation_euler.z=a
 save_render('snow_enclosure')

def katana():
 setup('katana',size=(1000,350),camera=(1.8,-11,6.1),target=(0,0,0),ortho=8.0)
 area('Blade reflection strip',(0,-5,-3),160,(1.,1.,1.),5,(0,0,0),shape='RECTANGLE',size_y=.5)
 steel=mat('Polished edge steel',(.67,.71,.75),.94,.20);spine=mat('Satin blade faces',(.44,.49,.55),.94,.27);dark=mat('Graphite grip',(.055,.068,.082),.32,.4);wrap=mat('Warm gray woven grip',(.7,.72,.71),.1,.63);guard=mat('Titanium guard',(.3,.34,.38),.9,.27)
 # Blade is a solid curved tapered cross section; the bevel catches a white strip.
 stations=[(-1.4,0,.22),(-.8,.02,.22),(0,.06,.215),(1,.13,.21),(2,.23,.195),(2.8,.33,.15),(3.23,.40,.0)]
 verts=[]
 for x,z,w in stations:verts.extend([(x,0,z-w-.025),(x,-.052,z-w*.68),(x,-.115,z+w*.28),(x,-.045,z+w),(x,.045,z+w),(x,.115,z+w*.28),(x,.052,z-w*.68),(x,0,z-w-.025)])
 faces=[]
 for j in range(len(stations)-1):
  for k in range(8):faces.append((j*8+k,j*8+(k+1)%8,(j+1)*8+(k+1)%8,(j+1)*8+k))
 faces.extend([tuple(range(7,-1,-1)),tuple((len(stations)-1)*8+k for k in range(8))])
 blade=mesh('Curved forged katana',verts,faces,spine);blade.data.materials.append(steel)
 for i,poly in enumerate(blade.data.polygons):poly.material_index=1 if i%8 in [0,1,5,6,7]else 0
 bevel(blade,.012,2)
 collar=cube('Habaki silver collar',(-1.5,0,0),(.24,.18,.52),steel,.03)
 tsuba=cylinder('Restrained oval tsuba',(-1.69,0,0),.49,.105,guard,96);tsuba.rotation_euler.y=math.pi/2;tsuba.scale.y=.65
 grip=cube('Rayskin grip',(-2.67,0,-.015),(1.81,.24,.43),dark,.09)
 for j in range(10):
  x=-3.48+j*.175
  # Alternating diagonal satin windings create legible tactile diamonds.
  for sign in [-1,1]:
   strip=cube('Grip winding %d %d'%(j,sign),(x,-.145,0),(.075,.035,.50),wrap,.015);strip.rotation_euler.y=sign*math.radians(30)
 cube('Kashira end cap',(-3.61,0,-.015),(.17,.28,.46),guard,.055)
 # Almost invisible linear highlight line follows the blade's hamon region.
 save_render('katana')

def pipe():
 setup('pipe',size=(1000,350),camera=(5,-11,5.3),target=(0,0,0),ortho=6.5)
 steel=mat('Brushed industrial steel',(.57,.62,.67),.95,.26)
 o=lathe('Hollow metal pipe',[(.49,-3),(.50,-2.98),(.50,2.98),(.49,3),(.40,3),(.39,2.98),(.39,-2.98),(.40,-3),(.49,-3)],steel)
 o.rotation_euler.y=math.pi/2
 save_render('pipe')

def bar():
 setup('bar',size=(1000,350),camera=(4,-11,5.3),target=(0,0,0),ortho=6.7)
 steel=mat('Milled rectangular steel',(.56,.61,.66),.92,.26)
 cube('Solid rectangular bar',(0,0,0),(6.,.55,.90),steel,.025)
 save_render('bar')

def rod():
 setup('rod',size=(1000,350),camera=(5,-11,5.3),target=(0,0,0),ortho=6.5)
 steel=mat('Ground round steel rod',(.57,.62,.67),.95,.25)
 o=cylinder('Solid round rod',(0,0,0),.36,6.,steel,160);o.rotation_euler.y=math.pi/2
 save_render('rod')

def neutral_panel():
 setup('panel-neutral',size=(2200,1520),camera=(0,0,14),target=(0,0,0),ortho=11.)
 white=mat('Cool white ceramic face',(.78,.81,.83),.15,.32)
 silver=mat('Neutral brushed aluminum',(.53,.58,.62),.8,.29)
 edge=mat('Recessed graphite seam',(.075,.09,.105),.4,.4)
 dark=mat('Smoked graphite glass',(.025,.038,.052),.27,.34)
 knob=mat('Porcelain control caps',(.76,.79,.82),.15,.26)
 def plate(name,x,y,w,h,z,thickness,material,radius=.03):
  return cube(name,((x-550.)/100.,(380.-y)/100.,z),(w/100.,h/100.,thickness),material,radius)
 plate('Neutral sculpted enclosure',550,380,1094,754,-.16,.32,silver,.12)
 plate('Recessed face seam',550,380,1078,738,.002,.022,edge,.07)
 plate('Porcelain body',550,380,1070,730,.025,.032,white,.06)
 for name,x,y,w,h in [('Header rail',550,84,1062,118),('Engine control rail',550,514,1062,216)]:
  plate(name+' seam',x,y,w+2,h+2,.054,.03,edge,.025)
  plate(name,x,y,w,h,.08,.025,white,.025)
 plate('Display silver bezel',550,289,1000,250,.065,.035,silver,.033)
 plate('Display dark inset',550,289,984,234,.09,.025,dark,.024)
 plate('Footer dark rail',550,679,1014,72,.074,.023,dark,.016)
 for i in range(7):
  x=112+146*i;loc=((x-550.)/100.,(380.-486)/100.,.13)
  cylinder('Knob socket %d'%i,loc,.343,.045,edge,96)
  torus('Silver knob bezel %d'%i,(loc[0],loc[1],.18),.312,.028,silver)
  cylinder('Ceramic knob cap %d'%i,(loc[0],loc[1],.19),.276,.095,knob,96)
  torus('Knob rim highlight %d'%i,(loc[0],loc[1],.239),.261,.009,white)
 for x in [30,1070]:
  cylinder('Chassis screw',((x-550.)/100.,(380.-729)/100.,.055),.028,.02,silver,48)
 # Neutral illumination replaces the source's lavender fill.
 for o in bpy.context.scene.objects:
  if o.type=='LIGHT':o.data.color=(1.,1.,1.)
 save_render('panel-neutral')

if __name__=='__main__':
 names=sys.argv[sys.argv.index('--')+1:] if '--' in sys.argv else ['soda','snowflake','snow_enclosure','katana','pipe','bar','rod','panel-neutral']
 for name in names:{'soda':soda,'snowflake':snowflake,'snow_enclosure':enclosure,'katana':katana,'pipe':pipe,'bar':bar,'rod':rod,'panel-neutral':neutral_panel}[name]()
