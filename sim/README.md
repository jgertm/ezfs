# Flight model limits

The simulation uses a semi-implicit Euler step at 250 Hz.
Normal gravity includes Earth rotation. It excludes local gravity anomalies and deflection of the vertical.

## Air and aerodynamics

- Wind has one speed and direction at all heights. The air has no humidity, gusts, turbulence, wind shear, or surface boundary layer.
- A nonstandard day uses one temperature offset and a pressure offset. The resulting profile does not preserve hydrostatic equilibrium.
- The standard atmosphere ends at 86 km. The simulator extends the last layer above that height.
- An aircraft uses one of two section models. The `subsonic` model applies approximately to Mach 0.6. It omits wave drag, shock stall, and transonic movement of the pressure centre.
- The `transonic` model applies to thin wings at each Mach number. Near Mach 1 it joins two theories with a smooth curve. It omits the unsteady motion of shocks and the buffet.
- The downwash at the tail uses incompressible flow at each Mach number. In supersonic flow it reaches points outside the Mach cone.
- The wave drag of the volume does not change with lift. The airframe bends only through the `reversal` pressure of a control, which decreases the lift of that control. The wing itself does not lose lift.
- The lifting-line model applies to wings with moderate or high aspect ratios and little sweep. The corrections for aspect ratio, sweep, and Mach number change only the lift slope.
- The rigid wake follows the body axis. A stalled wing does not shield the tail.
- The stall and the drag of a `subsonic` section use one range of Reynolds numbers. Circulation and separation have first-order delays.
- Ground effect uses a flat plane beneath the centre of gravity. It groups three strips for each reflection.
- The propeller slipstream has a constant radius. The fuselage changes lateral flow at the wing but omits vertical displacement and sidewash at the fin.
- The Cessna and the T-38A have the side force of its fuselage and wing (`side_interference`). Their fuselages take no side push from the slipstream swirl.
  The PC-21 and the F4U-1D omit the side force and keep the push, because their yaw trim depends on it.

## Engine and propeller

- The model has a maximum of one engine with a propeller, and four turbojets. Induced velocity is uniform across the disc. The propeller inflow has no swirl.
- The tip model omits wave drag. This makes the PC-21 propeller too efficient near its critical tip Mach number.
- The piston engine uses the best-power mixture and a cruise fuel-flow estimate.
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
- Only a script can stop one of two turbojets. The pilot stops all of them together.

## Controls and landing gear

- A control moves to force equilibrium at the speed of the pilot's hand or foot. A full throw takes 0.25 s, from F4U-4 flight tests. The model uses this time for all aircraft and for hands-off flight.
- A powered control follows a spring, a bobweight, and the trim. The model omits stability augmentation, such as a yaw damper.
- The model omits control inertia, friction, breakout force, actuator rate limits, elevator weight, and downsprings.
- Linear hinge moments omit changes at stall. The compressibility correction stops at critical Mach number.
- Differential linkages use the gearing at the centre. Trim tabs omit separate lift. Roll spoilers and tabs omit independent hinge moments.
- The airbrake adds drag without a pitching moment.
- Most hinge coefficients and all gearing use estimates. The PC-21 yaw compensation uses torque and dynamic pressure. The actual control law is unavailable.
- The Cessna model has excessive pitch stiffness, elevator authority and rudder authority. It underestimates the effect of power on stability.
  See the [handling comparisons](../assets/aircraft/c172sp/handling_test.rs).
- Gear struts use linear springs and damping. Retractable gear carries load only when down and locked. Gear drag omits the doors.
- Service and parking brakes use the same friction coefficient. A parked PC-21 can slide or tip on a steep slope.

## Damage

`State::damage` gives the wear and the fire of each part. See [damage.rs](src/damage.rs) for the parts and the effects.

- The mass of a part that is gone, the drag of holes, and the times of fires are estimates.
- A wing breaks at its root or at 60 % of its half span. It leaves no stump and does not strike the aircraft.
- A damaged control surface loses part of its effect. The stick force does not change, and the surface does not jam.
- A leak in a tank does not change the fuel.
- The times and the depth of the power losses of a worn engine are estimates.

## Structure

The `[structure]` record of an aircraft holds its published limits. See [structure.rs](src/structure.rs) for the rules.
A part bends above its limit load. It breaks at 1.5 times the limit after three seconds, and sooner at a higher load.
Above the dive speed, the control surfaces and the tail break after some seconds.

- The bend, the flutter times, and the difference in strength between left and right are estimates.
- A load breaks a wing at the root only. It does not break the fuselage or the tail.
- The strength of the gear comes from 14 CFR 23.473 and 23.499, not from the aircraft. It is thus too low for the F4U, which was built for carriers.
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

## Loads and instruments

Loads act as point masses. Paired seats and tanks divide the load equally.
The model omits the lateral moment from a single occupant or unequal fuel loads.
Fuel use does not change tank contents, inertia, or aircraft mass.
Station heights and spans use estimates. The empty mass and arm come from the handbook example.

The IAS display uses calibrated airspeed. The pitot-static model omits position error.
Use the handbook calibration table to convert indicated airspeed before a comparison.

See the [aircraft guide](../assets/aircraft/README.md) for the model inputs and independent references.
