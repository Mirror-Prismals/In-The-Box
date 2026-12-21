"""Build the native Rust artwork and universal In the Box VST3. Does not install or launch."""
from pathlib import Path
import os, plistlib, shutil, subprocess, tempfile, tomllib
root=Path(__file__).resolve().parent
output=root/'dist/In the Box.vst3'
target=Path(os.environ.get('CARGO_TARGET_DIR',root/'target')).resolve()
version=tomllib.loads((root/'Cargo.toml').read_text())['package']['version']
def run(*args): subprocess.run(list(map(str,args)),cwd=root,check=True)
with tempfile.TemporaryDirectory(prefix='in-the-box-art-') as temp:
 temp=Path(temp)
 run('rustc','--edition=2021','-O','tools/bake.rs','-o',temp/'bake')
 run(temp/'bake',temp/'faceplate-loaded.ppm')
 rendered = temp/'faceplate-loaded.png'
 faceplate = root/'assets/faceplate-loaded.png'
 run('sips','-s','format','png',temp/'faceplate-loaded.ppm','--out',rendered)
 if not faceplate.exists() or faceplate.read_bytes() != rendered.read_bytes():
  shutil.copyfile(rendered,faceplate)
for arch in ['aarch64-apple-darwin','x86_64-apple-darwin']:
 run('cargo','build','--locked','--release','--target',arch,'--target-dir',target)
contents=output/'Contents'; (contents/'MacOS').mkdir(parents=True,exist_ok=True)
run('lipo','-create',*[target/a/'release/libin_the_box.dylib' for a in ['aarch64-apple-darwin','x86_64-apple-darwin']],'-output',contents/'MacOS/In the Box')
(contents/'Info.plist').write_bytes(plistlib.dumps(dict(CFBundleExecutable='In the Box',CFBundleName='In the Box',CFBundleIdentifier='audio.mira.inthebox.vst3',CFBundlePackageType='BNDL',CFBundleShortVersionString=version,CFBundleVersion=version,LSMinimumSystemVersion='12.0',NSHighResolutionCapable=True)))
# Clean obsolete editor resources when rebuilding an older bundle in place.
old_web=contents/'Resources/jealous-web'
if old_web.is_dir(): shutil.rmtree(old_web)
licenses=contents/'Resources/ThirdParty'; licenses.mkdir(parents=True,exist_ok=True)
shutil.copyfile(root/'modules/hyacinth/crates/hyacinth-dsp/reference/quadrature/WebKit-LICENSE.txt',licenses/'Quadrature-WebKit-LICENSE.txt')
sdk=root/'support/Audio/Plugins/vendor/vst3sdk'
for part in ['', 'base', 'pluginterfaces', 'public.sdk']:
 shutil.copyfile(sdk/part/'LICENSE.txt',licenses/('Steinberg-VST3'+('-'+part if part else '')+'-LICENSE.txt'))
run('codesign','--force','--sign','-',output)
run('codesign','--verify','--strict',output)
print(output)
from tools.package_summer import package
package(root)
