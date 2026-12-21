# Hyacinth engine face artwork

The centerpiece artwork in this directory is baked in Blender. The production
Ultra material variants are documented under Native integration below.
Regenerate the centerpiece scenes from `../../tools/engine_face_blender.py` with Blender 5:

```sh
/Applications/Blender.app/Contents/MacOS/Blender -b -t 6 --python tools/engine_face_blender.py
```

Run from the Hyacinth crate directory. Optional names after `--` select individual
scenes: `soda snowflake snow_enclosure katana pipe bar rod panel-neutral`.
The source scene for each PNG is retained in its same-named `.blend` file. The
original `../Hyacinth Ultra.blend`, panel and other engine assets are untouched.

- `soda.png`: orange/white aluminum can, detailed rolled lid, open pull tab, bubbles.
- `snowflake.png`: separate ruby sixfold crystal; rotate this layer in the UI.
- `snow_enclosure.png`: fixed gray containment enclosure with a red energy seal.
- `katana.png`, `pipe.png`, `bar.png`, and `rod.png`: wide product renders, 1000×350 pixels, matching the four physical section choices.
- `panel-neutral.png`: retained rejected generic enclosure study; not used by the
  production Original Hyacinth profile.

Images use RGBA. Metal, ceramic, crystal, illumination, shadows and reflections
are baked. Runtime UI needs only texture compositing and transforms.

## Native integration

The production integration retains the **1440×980 Original Hyacinth
metallic profile**. Engine controls remain on the left, the visualizer is in the
center, modulation controls remain on the right, and modulation/routing remains
in the lower deck. These variants do not introduce a bottom-knob layout.

`../../tools/ultra_metal_variants.py` loads the original `../Hyacinth Ultra.blend`
and changes its materials only. Geometry, visibility, cameras, lighting placement
and layout are preserved and checked by the script. From the Hyacinth crate
directory, regenerate the four original-profile variants with:

```sh
/Applications/Blender.app/Contents/MacOS/Blender -b --python tools/ultra_metal_variants.py -- soda moonshine snow katana
```

Each variant has an editable `ultra-<engine>.blend`, a
`ultra-<engine>.png` faceplate, a `ultra-knob-<engine>.png` knob and a
`ultra-<engine>.json` validation record.

- **Soda:** orange coated metal and white trim. The orange/white can and bubbles
  occupy the center visualizer. Its pressure/rate XY interaction keeps the
  logarithmic cycle-rate mapping, pressure mapping and temporary Hold restore.
- **Monstrous Moonshine:** bluejay-blue metal and white trim. The existing
  harmonic bars and stereo waveforms retain their original visualizer colors;
  the housing color does not recolor the plotted signals.
- **Snowflake:** cold/dark gray metal and white trim. Only the red crystal rotates
  with the DSP's published angle; the gray containment housing stays fixed. The
  baked crystal is illustrative and shared across seed/voice shapes rather than
  being regenerated when seed or melt changes.
- **Katana:** warm medium-light gray metal and white trim. The center visualizer
  shows two smaller crossed bodies, choosing blade, pipe, bar or rod artwork from
  the individual body-shape controls, including manual edits.

The generic `panel-neutral` enclosure and its legacy 1100×760 preview are a
retained rejected alternative, not the production Ultra profile. Original
legacy engine tools keep their original ceramic face. Sound-generation code,
parameter IDs, ranges and serialized state are unchanged. Lighting, materials,
shadows and reflections are baked in Blender; the native panel composites
textures and applies inexpensive live transforms.
