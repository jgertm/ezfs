# Cirrus light samples

Run `bazelisk run -c opt --renderer=software //clouds:cirrus_sampling` for the CPU comparison.
The experiment compares direct transmission along the same rays with two light-sample patterns.

The shorter cone applies to one scattered cirrus layer at or above 6 km.
It keeps the distant light sample at 1.5 km. Additional layers, marine weather, and the reference march use the full pattern.

Each view has 48 by 32 rays. The experiment samples 160 m intervals to 64 km.
The dense calculation evaluates every pixel. The sparse calculation reconstructs a frame from the first Bayer turn in each block.
Mean absolute error measures the difference from the dense reference.

The comparison covers one weather epoch and solar direction.
It omits GPU filtering, edge erosion, adaptive ray steps, multiple scattering, scene occlusion, and accumulation across frames.
See the [shader](../../render/shaders/cloud_march.wgsl) for the selection criteria.
