import bpy
from pathlib import Path
root=Path(__file__).resolve().parent.parent/'assets'/'real-summer'
for stem in ['Real Summer Screens','Real Summer Class D Screens']:
 bpy.ops.wm.open_mainfile(filepath=str(root/(stem+'.blend')))
 for o in bpy.context.scene.objects:
  if o.name=='Serial engraving' or o.name.startswith(('Screen View ','AUTO ','DELTA ','Trim link ','Bypass ','BYPASS ')):
   o.hide_render=True
  if o.name=='Class D button engraving':o.data.body='AMP'
 bpy.context.scene.render.engine='CYCLES'
 bpy.context.scene.cycles.device='CPU'
 bpy.context.scene.cycles.samples=32
 bpy.context.scene.render.threads_mode='FIXED';bpy.context.scene.render.threads=8
 bpy.context.preferences.filepaths.save_version=0
 bpy.ops.wm.save_as_mainfile(filepath=str(root/(stem+'.blend')),compress=True)
 bpy.context.scene.render.filepath=str(root/('faceplate-class-d-screens.png' if 'Class D' in stem else 'faceplate-screens.png'))
 bpy.ops.render.render(write_still=True)
