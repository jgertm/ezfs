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

Two inactive multifunction displays flank the primary display. The bezel keys and lower controls have no function.
The model omits the secondary display, up-front controller, and optical head-up display.
Dimensions, lettering, and scale limits use estimates.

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
- [T-38A flight manual, T.O. 1T-38A-1 (1967), figure 1-8](../../assets/aircraft/t38a/reference/documents.toml)
- [FAA Pilot’s Handbook, chapter 8](https://www.faa.gov/regulationspolicies/handbooksmanuals/aviation/phak/chapter-8-flight-instruments)
