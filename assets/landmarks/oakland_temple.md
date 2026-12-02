Oakland California Temple scenery

The landmark uses original procedural geometry, with no redistributed photos,
texture imagery, or copied religious sculpture. Its factual reference is architect
Harold W. Burton's own description, reproduced by BYU Religious Studies Center:
https://rsc.byu.edu/sites/default/files/pub_content/pdf/Architectural_Features_of_the_Oakland_Temple.pdf
Pages 239–240 give the 210 × 190 ft stylobate, 21 ft coping, 54 ft principal
walls, 170 ft central tip and four 96 ft corner tips; white Sierra granite,
gold leaf and blue glass mosaic, perforated spires lit from inside and golden
exterior floodlighting. The north–south relief panels are represented by blank
35 × 13 ft panels. The original article gives an N2.5W main axis.

The Church's 2019 media kit independently confirms material and central height:
https://newsroom.churchofjesuschrist.org/multimedia/file/oakland-temple-media-kit.pdf
The Church's elevated exterior photograph informed stepped tower proportions:
https://newsroom.churchofjesuschrist.org/media/orig/LDS_Oakland-Exterior_029.jpg
That image is a reference only and is not licensed or redistributed by this project.

The JSON contains derived local metre outlines from OpenStreetMap ways 52391545
(upper temple) and 894014037 (base and north wings), retrieved 2026-12-02 from
https://www.openstreetmap.org/api/0.6/map?bbox=-122.201,37.806,-122.197,37.810
They are credited under ODbL 1.0: https://www.openstreetmap.org/copyright
The build's pinned regional OSM extract independently identifies these same ways.
Coordinates use centre 37.80777 N, 122.19910 W and the mapped approximately N5W
axis. This modest difference from the historic architect's axis is intentional.
Only these two building ways are owned; the visitors' center (52391566),
Interstake Center, adjacent houses, and road data remain in their existing layers.

The ground survey samples the delivered level-13 bare-earth terrain, in metres
above the WGS84 ellipsoid; it does not reinterpret a published sea-level height
as an ellipsoid height. A buried 9 m skirt accommodates terrain slopes without
flattening the hill or covering roads. Three levels use 0.4, 1.6 and 6.4 m
screen-error tolerances. All retain the five tips, stepped tower and both mapped
outlines. Fine lattice bands, blank relief panels and roof planting simplify with
range. Widths of towers, lattice spacing, small coping, planting and luminance
are scenic estimates rather than a measured restoration. The illumination uses
the existing dusk-dependent warm architectural lighting model.

Reproduce validation with `bazelisk test //assets/landmarks:oakland_temple_test`.
Views: `//gallery:oakland-temple-day`, `//gallery:oakland-temple-night`, and
`//gallery:oakland-temple-bay-approach`. These intentionally show the surrounding
hill and neighborhoods as well as the building.

Validation on 2026-12-02: delivered terrain centre 169.7219 m ellipsoidal;
all 24 base-outline vertices sampled between 167.0928 and 169.9271 m,
above the 160.7219 m buried skirt bottom and below the 176.1227 m coping.
This is consistent with the approximately 202 m sea-level hilltop once the
regional geoid offset is respected. Mesh levels contain 1,208 / 728 / 676
triangles, encoded as 20,307 / 12,507 / 11,742 bytes (44,556 total).

Final material assignments are 88–91, avoiding windmill 74–76 and the
existing building/port palette. Day, night and Bay-approach GPU views were
rendered and visually inspected with these assignments.
