# Vought F4U-1D Corsair

Press L to open the aircraft menu. Select **Vought F4U-1D Corsair**.
Use `?aircraft=f4u` for a direct start. The tailwheel gives the cockpit a high nose angle on the ground.

## Reference aircraft

The [Massey Air Museum](https://www.masseyaero.org/projects/corsair/) gives the span, empty weight, fuel capacity, engine rating and propeller data.
Use its 158-inch propeller. The [Smithsonian](https://airandspace.si.edu/collection-objects/vought-f4u-1d-corsair/nasm_A19610124000) gives 157 inches for its aircraft.
[Skytamer](https://www.skytamer.com/Chance_Vought_F4U-1D.html) gives the wing area and cruise speed.
The model uses the 41-foot span from Massey. The feet and metres in the Skytamer span entry disagree.

The hub is the origin. Stations increase aft in metres.
The flight model and the visible wings use the same stations at the two bends.
The visual model adds ribs at each rounded tip. A single aerodynamic strip covers each tip.

## Flight checks

The [March 1945 pilot’s handbook](https://www.vmfa251.org/pdffiles/Corsair%20Manual.pdf)
covers the F4U-1D. Pages 39–40 give idle stalls at 11,300 lb.
Page 45 corrects the cockpit indications for position error. Use the nearest
clean correction at 87 KIAS, three knots below the table. Interpolate the
landing column for all three flap settings. The simulation uses equivalent
airspeed, close to calibrated at these speeds. Fly the stalls at 3,000 ft
on a standard day and keep the reference CG when changing gross weight.

The [Navy performance sheet](https://www.wwiiaircraftperformance.org/f4u/f4u-1d-acp.pdf),
page 1 column 2, gives sea-level performance at 12,175 lb and 2,000 hp.
Use the handbook climb speed of 125 KIAS (127 KCAS). The scan partly obscures
the climb figure, so check it against curve 2 on page 5. The Navy loading
includes capped pylons and a rack. Their drag is not modeled separately.
Both test weights exceed the selectable pilot and fuel load. The tests add
mass at the reference CG to represent the missing equipment and payload.

Run `bazelisk run --renderer=software //assets/aircraft/f4u:flight_fit -- --rounds 12`
to fit, or replace `--rounds 12` with `--report` to compare without writing.
The fit uses clean and full-flap stalls, level speed and climb. The 20° and
30° stalls are independent checks. The four parameter ranges and the results
are in `flight.toml`. Wing drag rise reached its upper bound. The model understates the change in stall speed with flap extension.

| Condition | Reference | Flown | Fit tolerance |
|---|---:|---:|---:|
| Clean stall, KCAS | 85.0 | 80.9 | 5% |
| 20° stall, KCAS | 76.9 | 78.6 | 5% |
| 30° stall, KCAS | 74.7 | 78.0 | 5% |
| 50° stall, KCAS | 72.5 | 77.3 | 5% |
| Military level, KTAS | 298.1 | 297.1 | 4% |
| Military climb, ft/min | 2,930 | 3,064 | 10% |

The full-flap error of +6.7% exceeds the 5% target. The report flags it
and the regression test allows up to 8% for that point alone.

The propeller low-pitch offset, propeller profile drag and flap drag were
adjusted by hand before the fit. The stall measurement is sensitive to the
entry glide. At the menu load of 4,800 kg, the speed tool starts from 1.3
times its steady stall estimate and reports 90.1 KEAS clean and 74.7 KEAS
at full flap. The clean result exceeds the heavier handbook test’s result.
That reversal is unexplained. The menu uses 99 KEAS for rotation with the
flaps up and the upper end of the handbook approach range (95 KIAS).

## Geometry checks

The Navy three-view (printed page 7, PDF page 6) shows a level side view
with a sloped ground line. The hub is a modeling datum. No manufacturer
station drawing or independent loading arms were used. The front and plan
views span about 536 pixels at a page height of 1,230 pixels, or about
0.023 m per pixel. The side view spans about 436 pixels over 10.17 m.
Allow about 0.05 m for two pixels of line width when reading outlines.
The model is 10.42 m long and its tailplane spans 5.12 m against 5.03 m.
The main wheel track is 4.14 m against about 3.68 m on the drawing.
The projected aerodynamic trapezoids integrate to 29.63 m², 1.6% above
the published 314 ft² (29.17 m²). The build checks this within 2%.

## Estimates and limits

The model represents a clean aircraft with a pilot and internal fuel.
The balance envelope, station arms, inertia, control travel other than flaps and unfitted coefficients are estimates.
The wing profiles approximate the airfoils. The livery and cockpit instruments are illustrative.
The main wheels turn flat as the legs retract. Each leg carries a fairing.
The model omits separate wheel well doors, wing folding and the arresting hook.

The engine model uses propeller shaft speed. It assumes a reduction ratio of 0.45.
The RPM indication and exhaust sound use that shaft speed. The model omits supercharger stages and water injection.
Expect less power at altitude. The model has no combat systems.
The menu uses simulated stall margins and an estimated dive limit. These are game speeds.
