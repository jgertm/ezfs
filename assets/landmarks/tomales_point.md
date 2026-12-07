# Tomales Point

Tomales Point separates Tomales Bay from the Pacific. The ridge, coastal granite, and Bird Rock identify the point from the air.
The [landmark record](tomales_point.json) identifies the NPS map, USGS geology, and CDFW coastal reference.

The model uses level-13 USGS 3DEP terrain and the mapped water boundary.
Steep dry cells within four terrain samples of water receive a matt stone surface.
Bird Rock has a pale upper surface near 38.230129° N, 122.994193° W.
Each quad follows the southwest-to-northeast terrain diagonal. Its vertices sit 0.25 m above the ground.

The model does not identify individual outcrops, guano, or vegetation from imagery.
The 10 m terrain samples limit cliff detail. Coarser terrain can hide parts of the surface at a distance.

Run `bazelisk test //assets/landmarks:tomales_point_test` to check the mesh against the terrain and water.
Build `//gallery:tomales-point` to inspect the offshore approach.
