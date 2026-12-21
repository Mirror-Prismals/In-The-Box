# Release builds

The complete source ZIP on the In The Box release contains the tagged files, a Cargo configuration for offline builds and third-party dependencies pinned by Cargo.lock. Install the prerequisites listed in README before disconnecting. Run the same build commands from the extracted folder. To recreate the archive from the tag, run `python3 tools/package_source.py --output ../source-package` in a clean clone.

The plug-in wrapper lives in individual/lib.rs. Each individual build selects a single product and format. Real Summer and Starried import the exact rack modules. Hyacinth and Color Distortion depend on the shared engine and editor crates. CLAP builds omit the VST3 bindings. The rack includes the Steinberg guest SDK and Mirror stock interfaces under support. Their accompanying notices apply.

See NOTICE, COPYING, LICENSE-APACHE-2.0, VST3-RELEASE-LICENSE.txt and release-notices. Developer ID signing and notarization are distribution steps. Rebuilding locally does not require credentials.

The artwork is baked into the plug-ins. Editing the optional snow enclosure and soda Blender scenes with the original lettering requires Arial Bold. The font is not redistributed.
