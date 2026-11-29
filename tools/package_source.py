#!/usr/bin/env python3
"""Create the complete offline source package from a clean Git checkout."""
import argparse, datetime, hashlib, json, shutil, subprocess, zipfile
from pathlib import Path


def git(root, *args):
    return subprocess.check_output(['git', '-C', str(root), *args])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True,
                        help='New output directory outside the checkout')
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    output = args.output.resolve()
    if output.exists() or output.is_relative_to(root):
        parser.error('Use a new output directory outside the checkout')
    revision = git(root, 'rev-parse', 'HEAD').decode().strip()
    if git(root, 'status', '--porcelain', '--untracked-files=no').strip():
        parser.error('Commit tracked changes before packaging')
    import tomllib
    version = tomllib.loads((root / 'Cargo.toml').read_text())['package']['version']
    stage = output / f'InTheBox-{version}'
    stage.mkdir(parents=True)
    # Only committed files enter the archive; ignored builds and local files do not.
    for encoded in git(root, 'ls-files', '-z').split(b'\0'):
        if not encoded:
            continue
        relative = Path(encoded.decode())
        source = root / relative
        if source.is_symlink():
            raise RuntimeError(f'Symlink needs explicit packaging: {relative}')
        target = stage / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
    vendor = subprocess.check_output([
        'cargo', 'vendor', '--locked', '--versioned-dirs', 'third-party'
    ], cwd=stage, text=True)
    config = stage / '.cargo/config.toml'
    config.parent.mkdir(exist_ok=True)
    config.write_text(vendor + '\n[net]\noffline = true\n')
    (stage / 'SOURCE-PROVENANCE.json').write_text(json.dumps({
        'repository': 'https://github.com/Mirror-Prismals/In-The-Box',
        'commit': revision, 'version': version,
        'cargo_lock_sha256': hashlib.sha256((stage / 'Cargo.lock').read_bytes()).hexdigest(),
        'source': 'Committed repository files plus dependency sources pinned by Cargo.lock',
    }, indent=2) + '\n')
    archive = output / f'InTheBox-{version}-VST3-source.zip'
    # A fixed timestamp makes repeating the same source package reproducible.
    epoch = max(315532800, int(git(root, 'show', '-s', '--format=%ct', 'HEAD')))
    stamp = datetime.datetime.fromtimestamp(epoch, datetime.timezone.utc).timetuple()[:6]
    with zipfile.ZipFile(archive, 'w', compression=zipfile.ZIP_DEFLATED, compresslevel=6) as zipped:
        for path in sorted(stage.rglob('*')):
            if not path.is_file():
                continue
            info = zipfile.ZipInfo(path.relative_to(output).as_posix(), stamp)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o100644 << 16
            zipped.writestr(info, path.read_bytes())
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    (output / 'SHA256SUMS-source.txt').write_text(f'{digest}  {archive.name}\n')
    print(archive)


if __name__ == '__main__':
    main()
