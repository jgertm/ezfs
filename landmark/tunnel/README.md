# Fly-through tunnel

The `modeller_tunnel` program makes a tunnel that an aircraft can fly through.
The tunnel follows a surveyed straight hall.
It is a game element and is not true to the world.
The `slac-tunnel` setting (`app/src/settings.rs`) shows it in place of the SLAC Klystron Gallery.
With the setting off, the simulator shows the real gallery.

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
3. It opens the tunnel under each bridge deck that crosses the axis (`--bridges`, `--bridge-summaries`).
4. It sweeps the section along each run: shell, ribs at 20 ft, bays at each sector, lamps, and floor guide lights.
5. It writes three levels, the index entry, and the solid.

The I-280 decks are only 7.2 m to 7.6 m above the floor.
Thus the tunnel has a gap of about 68 m under them.
In the gap, the aircraft flies over the terrain under the bridge.

## Light

The inside surfaces have the `TUNNEL_LIT` finish (`render/shaders/materials.wgsl`).
By day, they receive 0.1 of the horizontal daylight outside: the threshold zone of CIE 88:2004.
At night, they receive 105 lx.
The lamps have the `TUNNEL_LAMP` finish at 20000 cd/m².
The inside surfaces cast no shadow.

## Collision

The solid holds one box for each straight piece of each run.
A hull point inside a box but outside the clear section crashes the aircraft (`sim/src/obstacle.rs`).
The ends and the gaps are open.

## Limits

- The section is about 1.6 times the real gallery.
- The floor rises by up to 2 m where the walls meet the slopes of the I-280 cut.
- The bridges, their piers, and other buildings do not crash an aircraft.
- The model omits the gallery's exposed columns and ventilators.
- The pause menu has no row for the setting. Use the address.
