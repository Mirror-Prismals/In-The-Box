"""Build the native Rust artwork and universal In the Box VST3. Does not install or launch."""
from pathlib import Path
import os, plistlib, shutil, subprocess, tempfile, tomllib
root=Path(__file__).resolve().parent
output=root/'dist/In the Box.vst3'
target=Path(os.environ.get('CARGO_TARGET_DIR',root/'target')).resolve()
version=tomllib.loads((root/'Cargo.toml').read_text())['package']['version']
def run(*args): subprocess.run(list(map(str,args)),cwd=root,check=True)
def strip_png_metadata(path):
 data=path.read_bytes()
 if data[:8] != b'\x89PNG\r\n\x1a\n': raise ValueError('Artwork baker did not emit PNG')
 output=bytearray(data[:8]); position=8
 while position<len(data):
  length=int.from_bytes(data[position:position+4],'big')
  chunk=data[position:position+length+12]
  if len(chunk)!=length+12: raise ValueError('Truncated artwork PNG')
  if data[position+4:position+8] not in (b'eXIf',b'tEXt',b'zTXt',b'iTXt',b'tIME'):
   output.extend(chunk)
  position+=length+12
 path.write_bytes(output)
with tempfile.TemporaryDirectory(prefix='in-the-box-art-') as temp:
 temp=Path(temp)
 run('rustc','--edition=2021','-O','tools/bake.rs','-o',temp/'bake')
 run(temp/'bake',temp/'faceplate-loaded.ppm')
 rendered = temp/'faceplate-loaded.png'
 faceplate = root/'assets/faceplate-loaded.png'
 run('sips','-s','format','png',temp/'faceplate-loaded.ppm','--out',rendered)
 strip_png_metadata(rendered)
 if not faceplate.exists() or faceplate.read_bytes() != rendered.read_bytes():
  shutil.copyfile(rendered,faceplate)
for arch in ['aarch64-apple-darwin','x86_64-apple-darwin']:
 run('cargo','build','--locked','--release','--target',arch,'--target-dir',target)
contents=output/'Contents'; (contents/'MacOS').mkdir(parents=True,exist_ok=True)
run('lipo','-create',*[target/a/'release/libin_the_box.dylib' for a in ['aarch64-apple-darwin','x86_64-apple-darwin']],'-output',contents/'MacOS/In the Box')
(contents/'Info.plist').write_bytes(plistlib.dumps(dict(CFBundleExecutable='In the Box',CFBundleName='In the Box',CFBundleIdentifier='audio.mira.inthebox.vst3',CFBundlePackageType='BNDL',CFBundleShortVersionString=version,CFBundleVersion=version,LSMinimumSystemVersion='12.0',NSHighResolutionCapable=True)))
run('codesign','--force','--sign','-',output)
run('codesign','--verify','--strict',output)
print(output)
