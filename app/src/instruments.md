# Cockpit instruments

The native and browser programs draw the panel with the same GPU primitives.
The panel uses aircraft coordinates. The camera projects it from the design eye each frame, including during a head turn.
Panel dimensions and placement use estimates. The panel draws above the scene without depth or dynamic light.

## Cessna 172S

The six circular flight instruments occupy the left side of the panel.
The opaque dashboard follows the fuselage between the windscreen and the instrument faces.
The model omits engine gauges, the radio stack, the glove box, and the yokes.

The airspeed arcs use the handbook markings.
The altimeter hands turn once per 1,000, 10,000, and 100,000 feet. The pressure scale stays at standard pressure.
The vertical-speed scale shows hundreds of feet per minute. The turn index indicates three degrees per second.
The ball uses sideslip to estimate lateral balance.

## PC-21

The central primary flight display has a round attitude display, circular speed and altitude scales, and a compass rose.
The altitude pointer turns once per 1,000 feet. Pitch marks have ten-degree intervals.
The altitude-trend bar projects altitude six seconds ahead. It uses 26 panel pixels per 100 feet.

The left display shows a [moving map](../../chart/README.md) with the heading up and the aircraft in the middle.
Photographs of the aircraft give the items in the first column. The items in the second column are estimates.

| Seen on the aircraft | Estimate |
|---|---|
| A chart on the full left display: pale land, cyan water, dark lettering | The exact colours, the height bands, and the look of airports and airspace |
| A compass rose, the heading above it, and a dotted ring at half the range | The rose and the route on top of the chart |
| The range at the right edge, with arrows, and the ranges 40 and 80 | The ranges 5, 10, and 20 |
| A white route with a yellow active leg | The colour of the selected heading, and the diamond of the track |
| Cyan words beside the keys, with a box around an active word | The selection of the words |

The map shows no woods, because the terrain tiles have none. Its green is a band of height.
By night the chart is darker, and the lettering is pale. This is an estimate.
**Map range** in the Aircraft Actions list sets the range from 5 NM to 80 NM. The route shows while there is a path for the flight management system.
The lower blocks show ground speed (`GS`), track (`TRK`), distance (`NM`), and time to go (`TTG`) to the end of the active leg.

The right multifunction display is inactive. The bezel keys and lower controls have no function.
The model omits the secondary display, up-front controller, and optical head-up display.
Dimensions, lettering, and scale limits use estimates.

Above the attitude display are the [modes](#modes). The selected airspeed and altitude are below their scales, and the rose has a mark at the selected heading.

## F4U-1D Corsair

The Corsair has six analogue instruments with a central attitude indicator. The airspeed scale has labels at 50-knot intervals up to 400 knots.
The vertical speed indicator shows up to 5,000 feet per minute in each direction.
The turn indicator uses a needle and a slip ball. The directional gyro shows heading on a horizontal drum.
The layout is an estimate. The panel omits engine instruments and armament controls.

## T-38A Talon

The panel shows airspeed, attitude, altitude, turn and slip, heading, and vertical speed on round instruments.
The airspeed dial has a window for the Mach number and labels in hundreds of knots. Its low speeds have wider spaces.
The vertical-speed scale shows up to 6,000 feet per minute. One width of the turn needle shows a turn of 1.5 degrees per second.
Each engine has a gauge for its speed and a gauge for its nozzle. The nozzle gauge follows the afterburner.
Lamps show the gear and the speed brake. A window shows the flaps in percent.
A window shows the fuel of the left and the right system in pounds. It is amber at low fuel.
The layout is an estimate. The panel omits the angle of attack, the exhaust temperature, the fuel flow, the hydraulic gauges, and the rear cockpit.

## Robinson R22

Six round instruments show the vertical speed, the airspeed, the engine and rotor speeds, the heading, the altitude, and the manifold pressure. There is no attitude indicator.
The tachometer has a scale for the engine on the left and a scale for the rotor on the right. At the same percentage the clutch does not slip.
The green, amber, and red marks come from the handbook. Two gauges show the fuel of each tank.
The lamps `STARTER`, `LOW FUEL`, `LOW RPM`, `ALT`, `OIL`, `GOV OFF`, and `FULL` operate. The other lamps stay dark.
The positions of the instruments follow the handbook. The faces are our own.

## Bf 109 E-3

Seven round instruments show the altitude, the compass, the boost, the airspeed, the turn and slip, the propeller pitch, and the engine speed.
The units are kilometres per hour, kilometres, and technical atmospheres absolute (ata). There is no attitude indicator and no vertical speed indicator.
One turn of the altimeter hand is one kilometre. The window shows the full kilometres.
The pitch indicator is a clock. It shows 12:00 at the fine stop, and an earlier time for a coarser pitch.
The amber and red marks come from the handbook. The amber arcs end at the limit for five minutes.
The gauge below shows the fuel in litres. The lamps show low fuel and the gear.
The positions of the instruments follow a photograph. The faces are our own, and they are larger than the real ones.
The pressure at the engine is an estimate at part throttle. The scale of the clock agrees with one time in the handbook.
The panel omits the temperatures, the oil and fuel pressures, and the clock of the cockpit.

## Boeing 737-800 and CRJ-700

Five displays show the flight, the heading, and the systems. Each pilot has a flight display and a heading display.
The flight display has an attitude display between tapes for speed and altitude. The tapes have marks at 10 knots and at 100 feet.
A red band starts at the greatest operating airspeed or Mach number, whichever is less. The bar beside the altitude shows the vertical speed up to 6,000 feet per minute.
The height above the ground shows below 2,500 feet. The bar below the bank scale shows the slip.
The centre display shows the fan speeds, the reversers, the fuel, the flaps in degrees, the spoilers, and the gear.
The layout, the colours, and the scales are our own. The panel omits the route, the standby instruments, and the temperatures.

## Modes

The PC-21, the SR22, the 737-800, and the CRJ-700 show the modes of the [autopilot](../../session/README.md#autopilot) above the attitude display:

1. The autothrottle: `SPD`, `CLB`, or `IDLE`
2. The lateral mode
3. The vertical mode
4. `ALT` in white, if ALT is armed

A vertical mode that cannot do what is selected is amber.
Blue numbers and marks show the selected airspeed, altitude, and heading. The numbers replace the units above the tapes.
The other aircraft show the modes only on the instrument line.

## Drawing

Each round face is one polygon. Its sides are within 0.01 panel pixels of the circle.
The attitude ground is that polygon. The attitude sky is the same polygon cut at the horizon, drawn over the ground.
Thus the face has no gap at any bank. Bezel rings use sectors with shared corners.
`//app:instruments_unit_test` rasterises the panels in software.
It sweeps bank each half degree at 1280x800, 1920x1080, and 3840x2160.

## Indications

The panels show calibrated airspeed, geometric altitude above mean sea level, and true heading.
Indications respond immediately. They omit magnetic variation, gyro drift, pressure adjustment, and instrument lag.
The project supplies its own stroke lettering for the panel and a separate bitmap face for the interface.

## Sources

- [Cessna 172S POH, figure 7-2](https://opwkqodbn2mrcgok.public.blob.vercel-storage.com/rle/C172SP_POH.pdf#page=170)
- [actual C172 airspeed indicator](https://commons.wikimedia.org/wiki/File:CessnaAirSpeed.jpg)
- [analogue C172 panel](https://northstarvfr.com/blogs/news/how-to-get-an-instrument-rating-7-steps-to-follow)
- [Cessna speed references](../../assets/aircraft/c172sp/reference/speeds.toml)
- [PC-21 supplier cockpit photograph and display description, page 2](https://assets.markallengroup.com/article-images/20063/CWCEC-WP-Pilatus.pdf#page=2)
- [PC-21 brochure](https://oldwww.pilatus-aircraft.com/data/document/Pilatus-Aircraft-Ltd-PC-21-Brochure.pdf), pages 15, 17, 20, 25, 40, and 41: the map and the navigation page
- [Skies Magazine on the PC-21](https://oldwww.pilatus-aircraft.com/data/news/Skies-Magazine-Article-PC-21-Pilatus-Aircraft-Ltd.pdf), page 4: the chart over water
- [Flight test of the PC-21](https://www.flightglobal.com/flight-test-pilatus-pc-21-fast-learner/84147.article): the digital map is on the left display
- [R22 handbook, pages 2-8 and 7-21](../../assets/aircraft/r22/reference/documents.toml)
- [Bf 109 E sources](../../assets/aircraft/bf109/reference/documents.toml): the handbook, page 18, and the photograph of the cockpit in R&M 2361
- [T-38A flight manual, T.O. 1T-38A-1 (1967), figure 1-8](../../assets/aircraft/t38a/reference/documents.toml)
- [FAA Pilot’s Handbook, chapter 8](https://www.faa.gov/regulationspolicies/handbooksmanuals/aviation/phak/chapter-8-flight-instruments)
