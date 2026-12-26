# Flight model limits

The simulation uses a semi-implicit Euler step at 250 Hz.
Normal gravity includes Earth rotation. It excludes local gravity anomalies and deflection of the vertical.

## Air and aerodynamics

- The weather has one wind for the whole Earth. It is the wind 10 m above open country, as an aerodrome reports it. The simulator has no source of real wind reports or forecasts.
- The [wind profile](src/wind.rs) gives the speed and direction at each height. It applies to neutral air. It omits the effect of a stable or unstable atmosphere, jet streams, and fronts.
- The profile has two surfaces: open country and open sea. It finds water by its height at sea level. Thus it treats an inland lake as land, and it omits cities and forests.
- [Hills](src/wind.rs) make the air rise on the windward side and sink on the lee side. Behind a steep crest, the wind is weak and rough.
- Hills do not make the wind faster at a crest or turn it around them. There are no mountain waves.
- Air rises in thermals under cumulus and sinks between them. Without cumulus, there are no thermals, only the turbulence of the sun.
- Clouds move with the reported wind, not with the wind at their height.
- The [turbulence](src/gusts.rs) is a field of place and time with the spectrum of von Kármán. Its strength comes from the wind, the heat of the sun, and cumulus clouds. In a calm without cumulus, the air is still.
- The [heat of the sun](src/convection.rs) uses the same value for each type of land. The air above the mixed layer is smooth. There is no turbulence from jet streams, wakes, or thunderstorms.
- The gust changes linearly across the aircraft. Eddies smaller than the aircraft have less effect.
- The air changes over four seconds when a flight starts or its weather changes.
- The menu levels Light, Moderate, and Severe are the levels of MIL-F-8785C. They replace the turbulence of the weather.
- The air has no humidity.
- A nonstandard day uses one temperature offset and a pressure offset. The resulting profile does not preserve hydrostatic equilibrium.
- The standard atmosphere ends at 86 km. The simulator extends the last layer above that height.
- An aircraft uses one of two section models. The `subsonic` model applies approximately to Mach 0.6. It omits wave drag, shock stall, and transonic movement of the pressure centre.
- The `transonic` model applies to thin wings at each Mach number. Near Mach 1 it joins two theories with a smooth curve. It omits the unsteady motion of shocks and the buffet.
- The downwash at the tail uses incompressible flow at each Mach number. In supersonic flow it reaches points outside the Mach cone.
- The wave drag of the volume does not change with lift. The airframe bends only through the `reversal` pressure of a control, which decreases the lift of that control. The wing itself does not lose lift.
- The lifting-line model applies to wings with moderate or high aspect ratios and little sweep. The corrections for aspect ratio, sweep, and Mach number change only the lift slope.
- The rigid wake follows the body axis. A stalled wing does not shield the tail.
- The air across a fuselage pushes on each part of its length. This drag slows a spin.
- The air along the span of a stalled fin adds to its force. The amount between a square plate and a long wing is an estimate (`Strip::stubby`).
- The stall and the drag of a `subsonic` section use one range of Reynolds numbers. Circulation and separation have first-order delays.
- Ground effect uses a flat plane beneath the centre of gravity. It groups three strips for each reflection.
- Air from one side carries the slipstream off the tail. The wing and the fuselage hold it for a distance of 1.5 times its radius. Air from behind does not carry it.
- The stalled wing also has the drag of the fuselage area that it runs through. With attached flow, the fuselage has it.
- The propeller slipstream has a constant radius. The fuselage changes lateral flow at the wing but omits vertical displacement and sidewash at the fin.
- The slipstream turns with all of the shaft's torque. A wing or a tailplane meets half of the rotation (`WING_SWIRL`).
- The fin meets the part `fin_swirl`. It is 0.5 for the Cessna, from a wind tunnel, and 1 for the F4U-1D, from flight tests.
  It is 0.5 for the PC-21, from a pilot's report.
- The slipstream rotation does not push the fuselage to one side.

## Helicopters

[helicopter.rs](src/helicopter.rs) gives the equations and their sources. A helicopter has one main rotor, one tail rotor, and one piston engine.

| Term | Meaning |
|---|---|
| Autorotation | The descent of a helicopter without power. The air turns the rotor. |
| Collective | The control that changes the pitch of all the main blades together. |
| Cyclic | The control that tilts the disc of the main rotor. |

- The model averages the loads of the blades over one turn. It omits the vibration of each blade passage.
- The blades hinge at the shaft. The model omits offset hinges, hubs without hinges, and pitch changes from flapping.
- Induced velocity has a mean and one gradient across the disc. Each has a delay.
- The model includes ground effect, translational lift, the vortex ring state, and the stall of the retreating blade. It omits dynamic stall.
- Ground effect uses a flat plane beneath the rotor. A slope or the edge of a roof has the same effect as level ground.
- The tail rotor has its own inflow and its own vortex ring state, thus wind from the left can start a turn to the right. It omits the vortices of the main rotor.
- The loss of the tail rotor thrust at the fins is a number in the data.
- The hub meets the mast at a published angle. A hub that leans on the mast breaks it. The time to break it is an estimate.
- The gains of the governor and the shape of the correlator are estimates.
- The wake of the main rotor is a tube. Its speed doubles far below the disc. It meets the stabilizer, the fins, and the fuselage.
- Twelve points on the edge of each disc strike the ground and solid objects. A main rotor that strikes something ends the flight.

## Engine and propeller

- The model has a maximum of one engine with a propeller, and four jets: turbojets or turbofans. Induced velocity is uniform across the disc. The propeller inflow has no swirl.
- The shocks at the blade tips add drag if the propeller has a `thickness`. They do not change the lift. The 172S and the PC-21 have none.
- The piston engine uses the best-power mixture. Its fuel flow is that of a lean mixture. An `enrichment` adds the fuel of a rich mixture at high power.
- A `supercharger` gives the power at full throttle at six heights. It has no lever, no lag, and no limit on the manifold pressure.
- The turboprop has one lagged power state. Weight on the wheels selects ground idle and the ground fine pitch stop.
- The pilot cannot select beta or reverse. The model omits engine starts, independent gas-generator speed, and separate torque and temperature limits.
- The low-speed power limit varies linearly between two fitted airspeeds.
- Fuel cutoff leaves a governed propeller at its blade angle. Fuel restoration gives immediate ignition.
- The turbine and gearbox have no friction. Aerodynamic drag alone slows the propeller after cutoff.
- The PC-21 governor uses estimated gain and rate. Full power can cause overspeed. The model omits the overspeed governor.

## Turbojets

- A turbojet follows a steady cycle at each instant. The speed of its spool and its afterburner have first-order delays.
- The model omits starts, relights, compressor stalls, and flameouts. Fuel restoration gives immediate ignition.
- The intake loss depends on the flow and the Mach number. It omits the angle of attack and the sideslip.
- The exhaust does not change the flow around the airframe. It has no swirl.
- The fuel control lowers the speed in cold air. The model omits all other limits of the control.
- A turbofan has one lagged speed, that of its fan. Its core follows without a delay. Its parts keep their efficiency at each speed.
- A turbofan can have a reserve. The engine adds it at full throttle when another engine has no fuel or has failed, at any height and speed.
- The air and the power that the aircraft takes from a turbofan are not modelled. The idle speed does not increase for the approach.
- A thrust reverser does not blow on the airframe, and it does not take its own exhaust in at a low speed.
- Only a script can stop one of two jets. The pilot stops all of them together.

## Controls and landing gear

- A control moves to force equilibrium at the speed of the pilot's hand or foot. A full throw takes 0.25 s, from F4U-4 flight tests. The model uses this time for all aircraft and for hands-off flight.
- A powered control follows a spring, a bobweight, and the trim.
- A yaw damper works through the actuator of the rudder trim and shares its travel. It ignores a yaw rate that lasts.
- The model has no pitch damper and no aileron-to-rudder interconnect.
- As the wing stalls, the pilot can push a stick with 100 lbf and a pedal with 290 lbf (NACA TN 550). The pull does not change.
- The model omits control inertia, friction, breakout force, actuator rate limits, elevator weight, and downsprings.
- Linear hinge moments omit changes at stall. The compressibility correction stops at critical Mach number.
- Differential linkages use the gearing at the centre. A stabilator with `one_gearing` has the same gearing from stop to stop. Trim tabs omit separate lift. Roll spoilers and tabs omit independent hinge moments.
- The airbrake adds drag without a pitching moment. Spoilers also decrease the lift of their strips.
- Slats follow the flaps, or the air moves them. Free slats go in and out with the suction on the nose of their own wing. They delay the stall of their strips. The area that slats and flaps add does not move the centre of lift.
- A radiator flap opens with the power and closes with the airspeed. It adds drag. The model omits its time to move and the coolant temperature.
- The autobrake holds a deceleration on a dry runway. The model omits the brakes' heat, the rejected take-off setting, and the antiskid.
- The tiller and the pedals are one control. The steering angle decreases with the speed.
- Most hinge coefficients and all gearing use estimates. The PC-21 yaw compensation uses torque and dynamic pressure. The actual control law is unavailable.
- The Cessna model has excessive pitch stiffness, elevator authority and rudder authority. It underestimates the effect of power on stability.
  See the [handling comparisons](../assets/aircraft/c172sp/handling_test.rs).
- Gear struts use linear springs and damping. Retractable gear carries load only when down and locked. Gear drag omits the doors.
- Rain makes the ground wet at once, and it dries as soon as the rain stops. A wet tyre holds less under the brakes ([14 CFR 25.109](src/ground.rs)).
- Each aircraft uses the friction for a tyre at 100 psi and one anti-skid class. The model omits standing water, hydroplaning, and wet side friction.
- Service and parking brakes use the same friction coefficient. A parked PC-21 can slide or tip on a steep slope.

## Damage

`State::damage` gives the wear and the fire of each part. See [damage.rs](src/damage.rs) for the parts and the effects.

- The mass of a part that is gone, the drag of holes, and the times of fires are estimates.
- A wing breaks at its root or at 60 % of its half span. It leaves no stump and does not strike the aircraft.
- A damaged control surface loses part of its effect. The stick force does not change, and the surface does not jam.
- The rate of a leak is an estimate. The tanks of the F4U-1D do not seal themselves.
- The times and the depth of the power losses of a worn engine are estimates.

## Structure

The `[structure]` record of an aircraft holds its published limits. See [structure.rs](src/structure.rs) for the rules.
A part bends above its limit load. It breaks at 1.5 times the limit after three seconds, and sooner at a higher load.
Above the dive speed, the control surfaces and the tail break after some seconds.

- The bend, the flutter times, and the difference in strength between left and right are estimates.
- A load breaks a wing at the root only. It does not break the fuselage or the tail.
- The strength of the gear comes from 14 CFR 23.473 and 23.499, or 25.473 for a transport, not from the aircraft. It is thus too low for the F4U, which was built for carriers.
- The dive speeds of the 172S, the F4U-1D, and the T-38A are not published. The model uses the limit speed divided by 0.9.
- The engine and the propeller do not break at a high speed.

## A crash

The aircraft crashes when the fuselage touches the ground or breaks. The wreck then falls and slides until it lies still.
See [wreck.rs](src/wreck.rs) for the contacts, the friction, and the speeds that break a part.
In a flight with `Earth::loads_break` off, each contact without a wheel is a crash, and no part breaks.

- The friction, the speeds that break a part, and the speed that sets the fuel on fire are estimates.
- The wreck loses each part whole. The part falls by itself in the picture only, by [burning.rs](../app/src/burning.rs). Its mass and its drag are estimates.
- A lost propeller and the smallest of more than eight lost parts disappear. Lost parts have no shadow.
- The fuselage stays in one piece, and the ground does not change.
- Water stops what meets it as the ground does. It then bears no wheel, and the wreck sinks at 0.5 m/s, which is an estimate.
- The depth of the water is not known. A wreck stops when all of it is under the surface.
- A wreck slower than 10 m/s loses no more parts on an object.

## Fuel

The engines burn the fuel of the tanks. The mass, the centre of gravity, and the inertia change with it.
See [fuel.rs](src/fuel.rs) for the tanks and [mass.rs](src/mass.rs) for the mass.

- An engine draws equally from all its tanks. The model omits the fuel selector and the crossfeed switch.
- An engine with empty tanks draws from the tanks of the other engine. In the T-38A the pilot must open the crossfeed valve for this.
- The fuel does not move in a tank. The model omits the unusable fuel, and an engine runs at all load factors.
- The places of the tanks are estimates, except the arm of the tanks of the 172S.

## Loads and instruments

Loads act as point masses. Paired seats divide the load equally, thus the model omits the lateral moment from a single occupant.
Station heights and spans use estimates. The empty mass and arm come from the handbook example.

The IAS display uses calibrated airspeed. The pitot-static model omits position error.
Use the handbook calibration table to convert indicated airspeed before a comparison.

See the [aircraft guide](../assets/aircraft/README.md) for the model inputs and independent references.
