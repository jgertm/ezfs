# Randomness

All players use the same world seed. A random value depends on the seed, the stream, the position, and the simulation time.
The terrain tile, camera, and frame rate do not affect the value.

Use a separate stream for each independent effect.
Use the stream identifier from the [Rust implementation](src/).
Use the same identifier in the [shader](../render/shaders/noise.wgsl).

The spatial grid consists of cubes in Earth-centred, Earth-fixed coordinates.
Use the simulation clock in UTC for a field that changes with time.
The CPU and GPU must agree on the grid cell and the hash.
Floating-point interpolation can differ between devices.
