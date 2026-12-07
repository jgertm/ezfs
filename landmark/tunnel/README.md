# Fly-through tunnel

The `modeller_tunnel` program makes a tunnel that an aircraft can fly through.
The tunnel follows a surveyed straight hall.
The simulator draws the SLAC Klystron Gallery as such a tunnel.
The tunnel is a game element and is not true to the world.
Its clear section is about 1.6 times the real section of the gallery.
The tunnel owns the mapped way of the gallery, so the ordinary buildings do not draw it.

## Glossary

| Term | Meaning |
|---|---|
| Clear section | The free space inside the tunnel: a width and a height above the floor. |
| Envelope | The space that an aircraft hull fills at up to 15° of bank. |
| Gap | A part of the axis without tunnel, under a bridge deck. |
| Run | A part of the axis between two gaps or ends. |
| Solid | The collision volume: `sim::obstacle::Tube` as JSON. |

## Clear section

The real gallery is 30 ft wide and 15 ft high (Blue Book, ch. 27, pp. 1121–1125).
The accelerator housing is 11 ft wide and 10 ft high.
Neither one is large enough for the C172 (span 10.97 m) or the PC-21 (span 9.11 m).

The tunnel has a clear section of 13.8 m by 7.2 m.
That is the largest envelope plus a margin on each side for pilot response.
The margin is V·ψ·(τ + φ/p + ψV/(2g·tan φ)).
In it, τ = 0.35 s (McRuer–Jex), ψ = 1° of heading error, and p is the roll rate.
The vertical margin uses 0.5 g of normal load error.

| Aircraft | Speed | Width, m | Height, m |
|---|---|---|---|
| C172 | 120 kt | 13.25 | 5.38 |
| PC-21 | 220 kt | 12.96 | 6.65 |
| PC-21 | 250 kt | 13.72 | 7.17 |

## Geometry

1. The program fits the floor to the hall survey at the published grade of 0.5% down to the east.
2. It lifts the floor where the drawn terrain is higher, so that no ground shows inside.
3. It ramps the floor up at 3% or less toward higher ground inside and up to 150 m past each end.
4. It opens the tunnel under each bridge deck that crosses the axis (`--bridges`, `--bridge-summaries`).
5. It sweeps the section along each run: shell, ribs at 20 ft, bays at each sector, lamps, and floor guide lights.
6. It writes three levels, the index entry, and the solid.

The I-280 decks are only 7.2 m to 7.6 m above the floor.
Thus the tunnel has a gap of about 68 m under them.
In the gap, the aircraft flies over the terrain under the bridge.

## Start on final

The approach is from the west.
From the east, a mapped building stands in line with the portal 150 m out.
The ground there also rises 7 m and falls 16 m within 600 m of the portal.

Open this address to start 1 km west of the west portal on the tunnel axis, 25 m above the ground:

    ?lat=37.411014&lon=-122.250395&agl=25&heading=81.5&speed=61.7

1. Descend at about 3.6° over the hill.
2. Level off 150 m before the portal with the aircraft at mid height, 3.6 m above the floor.
3. Hold the axis to the east portal.

For the native program, give the same query with `--query`.
`the_start_on_final_leads_through_the_tunnel` flies this approach in a C172 at 120 kt.

## Light

The inside surfaces have the `TUNNEL_LIT` finish (`render/shaders/materials.wgsl`).
By day, they receive 0.1 of the horizontal daylight outside: the threshold zone of CIE 88:2004.
At night, they receive 105 lx.
The floor receives all of it, the walls 0.7, and the ceiling 0.4.
The lamp faces have the `TUNNEL_LAMP` finish at 8 times the luminance of a white surface under that light.
The inside surfaces cast no shadow. They receive no sun, sky, or ground light, only that of the tunnel and of the aircraft's lamps.

## Collision

The solid holds one piece for each straight part of each run.
Each piece has four solid boxes: two walls, the roof, and the floor slab.
The aircraft crashes when the extent of its hull points overlaps a box (`sim/src/obstacle.rs`).
Thus a thin wall between two hull points also stops it.
The ends and the gaps are open.

The scripted flights in `assets/landmarks/slac_tunnel_flight_test.rs` fly from 300 m west of the west portal:

- The C172 at 120 kt and the PC-21 at 220 kt fly through the middle.
- A C172 with its wing tip in the north wall crashes at the portal.
- A C172 above the roof flies as it does with no tunnel.
- A C172 from the start on final comes down to the axis and flies through.

## Limits

- The section is about 1.6 times the real section of the gallery.
- The floor rises by up to 4.6 m above the graded base where the walls meet the slopes of the I-280 cut and near the east end.
- The ground 400 m to 1200 m west of the west portal is 9 m to 40 m above the floor. An aircraft reaches the height of the tunnel within 350 m of the portal.
- The bridges, their piers, and other buildings do not crash an aircraft.
- The model omits the gallery's exposed columns and ventilators.
