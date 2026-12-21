"""Stage optional Mirror stock packages from the signed universal build."""
from pathlib import Path
import json
import plistlib
import shutil
import subprocess
import tempfile

def clone_binary(source, dest):
    with tempfile.TemporaryDirectory(dir=dest.parent) as temp:
        copy=Path(temp)/dest.name
        subprocess.run(["cp","-c",source,copy],check=True)
        copy.replace(dest)


def package(root):
    dist = root / 'dist'
    vst = dist / 'In the Box.vst3/Contents'
    binary = vst / 'MacOS/In the Box'
    info = plistlib.loads((vst / 'Info.plist').read_bytes())
    for identity, name in [('real-summer', 'Real Summer'), ('in-the-box', 'In the Box')]:
        directory = dist / 'Mirror Mod Packages' / identity
        lib = directory / 'lib'
        lib.mkdir(parents=True, exist_ok=True)
        module = lib / 'stock.dylib'
        clone_binary(binary, module)
        subprocess.run(['codesign', '--force', '--sign', '-', '--identifier',
                        'audio.mira.stock.' + identity, module], check=True)
        subprocess.run(['codesign', '--verify', '--strict', module], check=True)
        shutil.copytree(vst / 'Resources/ThirdParty', directory / 'LICENSES', dirs_exist_ok=True)
        manifest = dict(schema_version=1, api_version=1, kind='mirror-stock',
                        id=identity, name=name, version=info['CFBundleVersion'],
                        dependencies=[], exports=[], capabilities=['stock-dsp'])
        (directory / 'mod.json').write_text(json.dumps(manifest, indent=2) + '\n')


if __name__ == '__main__':
    package(Path(__file__).resolve().parents[1])
