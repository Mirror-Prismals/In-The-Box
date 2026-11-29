#!/usr/bin/env python3
"""Regenerate reference fixtures from the original C++ 0.14 source.

Usage: python3 reference/regenerate.py /path/to/RealTape-0.14
Optional: --sdk /path/to/vst3sdk --libs /path/to/built/sdk/libs
"""
from pathlib import Path
import argparse
import subprocess
import tempfile

parser = argparse.ArgumentParser()
parser.add_argument('source', type=Path)
parser.add_argument('--sdk', type=Path)
parser.add_argument('--libs', type=Path)
args = parser.parse_args()
root = Path(__file__).resolve().parent.parent
source = args.source / 'source'
fixtures = root / 'tests' / 'fixtures'
with tempfile.TemporaryDirectory(prefix='realtape-oracle-') as temporary:
    binary = Path(temporary) / 'tape-oracle'
    subprocess.run(['clang++', '-std=c++17', '-O2', '-ffp-contract=off', '-I', str(source),
                    str(root/'reference/oracle.cpp'), '-o', str(binary)], check=True)
    subprocess.run([str(binary), str(fixtures/'tape-014.f64le')], check=True)
    if args.sdk and args.libs:
        binary = Path(temporary) / 'processor-oracle'
        subprocess.run(['clang++', '-std=c++17', '-O2', '-ffp-contract=off', '-DRELEASE=1',
                        '-I', str(source), '-I', str(args.sdk),
                        str(root/'reference/processor_oracle.cpp'),
                        str(source/'reelisticproprocessor.cpp'),
                        *[str(args.libs/name) for name in ('libsdk.a','libsdk_hosting.a','libsdk_common.a','libbase.a','libpluginterfaces.a')],
                        '-framework', 'CoreFoundation', '-o', str(binary)], check=True)
        subprocess.run([str(binary), str(fixtures/'processor-014.f64le')], check=True)
