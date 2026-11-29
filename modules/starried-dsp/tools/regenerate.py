#!/usr/bin/env python3
"""Regenerate oracle data from the unmodified C++ prototype (not needed to run Rust tests).
Usage: python3 tools/regenerate.py --source /path/to/Starried --build /path/to/Starried/build --sdk /path/to/vst3sdk
The build directory must contain the original starried_processor_test objects/static libraries.
"""
import argparse, pathlib, subprocess, tempfile
p=argparse.ArgumentParser();p.add_argument('--source',type=pathlib.Path,required=True);p.add_argument('--build',type=pathlib.Path,required=True);p.add_argument('--sdk',type=pathlib.Path,required=True);a=p.parse_args();root=pathlib.Path(__file__).resolve().parent.parent
with tempfile.TemporaryDirectory(prefix='starried-oracle-') as td:
 out=pathlib.Path(td)
 subprocess.run(['c++','-std=c++17','-O2','-ffp-contract=off','-I'+str(a.source/'src'),str(root/'tools/reference_engines.cpp'),'-o',str(out/'engines')],check=True)
 subprocess.run([str(out/'engines'),str(root/'tests/cpp-oracle.bin')],check=True)
 obj=a.build/'CMakeFiles/starried_processor_test.dir'
 # CMake object paths include the SDK's absolute path beneath the target directory.
 mem=obj/str(a.sdk/'public.sdk/source/common/memorystream.cpp.o').lstrip('/')
 cmd=['c++','-std=c++17','-O2','-DNDEBUG','-I'+str(a.source/'src'),'-I'+str(a.sdk),str(root/'tools/reference_processor.cpp')]
 cmd += [str(obj/'src'/s) for s in ['Processor.cpp.o','Controller.cpp.o','Editor.mm.o','PresetFiles.cpp.o']]+[str(mem)]
 cmd += [str(a.build/'lib/Release'/s) for s in ['libsdk.a','libsdk_hosting.a','libsdk_common.a','libbase.a','libpluginterfaces.a']]
 cmd += ['-framework','Cocoa','-framework','UniformTypeIdentifiers','-framework','QuartzCore','-o',str(out/'processor')]
 subprocess.run(cmd,check=True);subprocess.run([str(out/'processor'),str(root/'tests/cpp-processor-oracle.bin')],check=True)
