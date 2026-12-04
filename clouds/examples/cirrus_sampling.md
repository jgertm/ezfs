# Direct light in scattered high cirrus

Run `bazelisk run -c opt --renderer=software //clouds:cirrus_sampling` locally. For a renderer A/B, flip `CIRRUS_SHORT_CONE` in cloud_march.wgsl and rebuild. The experiment selects the existing two-sample 240 m cone for isolated three- or four-okta cirrus based at 6 km or higher. It retains the 1.5 km light sample. Both modes integrate identical eye-ray extinction. Additional cloud layers, marine weather and the truth march keep their original light sampling.

The CPU experiment uses the crate's three-dimensional weather and extinction field. Each of 48 × 32 rays integrates 160 m segments to 64 km. The dense reference evaluates the baseline cone at every pixel. The sparse comparison takes the first Bayer turn of each 8 × 8 block and reconstructs the sky with the resolve's bilinear fresh-ray weights, as on a cut without usable history. The scalar signal is direct transmission weighted by each segment's contribution to opacity, on a 0–1 scale.

| View | Dense mean opacity | Sparse opacity bias | Baseline sparse MAE | Candidate dense MAE | Candidate sparse MAE | Baseline → candidate light field evaluations |
|---|---:|---:|---:|---:|---:|---:|
| Below | .4992 | −.0131 | .12416 | .00046 | .12418 | 118727 → 90897 |
| Grazing the base | .6011 | −.0383 | .07499 | .00029 | .07513 | 335035 → 307467 |
| Inside, new heading | .8091 | +.0152 | .03470 | <.00001 | .03470 | 331791 → 313359 |
| Above, looking down | .7934 | +.0127 | .02843 | .00230 | .02808 | 251083 → 207345 |
| Cumulus below cirrus | .9718 | −.0034 | .08464 | 0 | .08464 | 87950 → 87950 |

MAE is mean absolute error against the dense baseline direct signal. Counts cover the full dense grid. The greatest change in dense light was looking down through the upper edge. Sparse first-frame error exceeded the cone change in all four cirrus views. Sparse opacity bias is shared by both modes.

The deliberately coarse image spans about 33° horizontally. It stresses recovery after a cut, and its errors depend on angular resolution. The experiment covers one weather epoch and sun direction. It omits GPU footprint filtering, edge erosion, adaptive eye steps, phase, multiple scattering, scene occlusion and temporal accumulation. Dense here describes image sampling rather than a converged physical light integral. On Steam Deck with the photo-guided cirrus field, the shorter cone reduced the settled grazing cloud pass from 5.97 to 4.16 ms and moving p95 from 39.66 to 34.35 ms. The below, above and Boulder-style views saved 1.90, 1.56 and 0.90 ms of settled cloud time. Matched fixed pictures differed by at most two levels per 8-bit channel. The renderer enables the shorter cone for eligible high scattered cirrus.
