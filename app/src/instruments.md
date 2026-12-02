# Cockpit instruments

Both hosts draw the instrument faces with the GPU UI primitives. Layout coordinates describe a flat panel in the model's axes at a fixed aircraft station. Projection uses the model’s current design eye. The camera projects its triangles for every frame, including during a head pan. Panel dimensions and placements are estimates. The panel is composited over the scene and has no scene depth or dynamic lighting.

The Cessna’s opaque dashboard closes the inside of the fuselage from the windshield base to the instrument face. Its outline follows the airframe cross-sections.

The Cessna follows the analog 172S panel. The pilot’s six circular instruments occupy the left side, with the attitude indicator over the directional gyro. The reference panel extends to engine gauges, a center radio stack and a right glove box. Those details and the yokes are omitted. [Cessna 172S POH, figure 7-2](https://opwkqodbn2mrcgok.public.blob.vercel-storage.com/rle/C172SP_POH.pdf#page=170)

The airspeed arcs follow the 172S handbook markings transcribed in the aircraft asset. The short altimeter hand turns once per 10,000 feet, the long hand once per 1,000 feet. The numeric window resolves higher altitudes. The turn instrument shows heading rate with 3 degrees per second at the index. Its ball approximates lateral balance with sideslip. [Cessna speed references](../../assets/aircraft/c172sp/reference/speeds.toml)

The PC-21 shows indicated knots on the left, MSL feet on the right, true heading and vertical speed below. The magenta bar projects six seconds of climb on the altitude scale. Pitch marks are spaced ten degrees apart. This is a simplified PFD layout. The center portrait display sits between two inoperative MFDs, following the front cockpit pictured by the mission-computer supplier. Bezel keys are represented without interaction. The secondary display, up-front controller and optical HUD are omitted. The drawn symbology is generic and does not reproduce a particular customer’s software configuration. [PC-21 supplier cockpit photograph and display description, page 2](https://assets.markallengroup.com/article-images/20063/CWCEC-WP-Pilatus.pdf#page=2) Instrument conventions follow the [FAA Pilot’s Handbook, chapter 8](https://www.faa.gov/regulationspolicies/handbooksmanuals/aviation/phak/chapter-8-flight-instruments).

Both panels use the simulator's equivalent airspeed for IAS, geometric MSL altitude, and true heading. The instruments respond immediately, without pressure-setting adjustments, magnetic variation, gyro drift, or instrument lag.

The cockpit lettering is original stroke artwork distributed with this project. The analog dials use narrow, heavier numerals with rounded bowls and an open four. The PFD uses wider, regularly spaced numerals with chamfered corners. These approximate the markings in the cited cockpit references. Neither reference identifies a proprietary font.
