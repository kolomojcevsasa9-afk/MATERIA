# Upstream artwork

The pixel artwork in `src/pets.ts` is derived from
[abderrahimghazali/clawd-pet](https://github.com/abderrahimghazali/clawd-pet),
licensed under MIT. The source SVGs were converted at upstream commit
[`b208f0c04a4084a17f4e5f5adf5198a752be0b36`](https://github.com/abderrahimghazali/clawd-pet/tree/b208f0c04a4084a17f4e5f5adf5198a752be0b36).

The converter samples the SVG rectangles (plus the small polygon/path/circle
accents), inherited colors, transforms and CSS keyframes. It produces eight
12×10-pixel frames per pet and packs each pair of vertical pixels into one
Unicode half-block terminal cell. The torso, arms and four legs are aligned to
an integer pixel grid based on `clawd-static-base.svg` to keep the silhouette
solid at terminal size.
