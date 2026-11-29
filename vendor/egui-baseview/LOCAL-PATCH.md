Vendored from BillyDM/egui-baseview commit 11f487fe915d6208961064e619474b98f971594a (MIT).

Only Color Distortion uses this copy. The wgpu surface resize check now requires
an MSAA texture only when multisampling is enabled. The upstream default disables
MSAA, which previously caused Surface::configure on every rendered frame.
Cargo workspace inheritance is flattened to make this an independent path dependency.

The window backend applies egui zoom to its input geometry and uses the scale
from each egui output for tessellation and painting. It also updates the Metal
surface dimensions after a Cocoa child-view resize that sends no size event.
