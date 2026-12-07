# Aircraft sound limits

The synthesizer estimates piston and turbine exhaust levels. The core spectrum has a fixed 400 Hz peak.
The jet model uses an estimated peak Strouhal number of 0.2.
The piston aircraft has propeller and wind sound. It has no separate firing sound.

The cabin uses fitted transfer functions. The Cessna uses the PC-21 cabin response.
The model omits structural transmission, windscreen response, helmet attenuation, and canopy stiffness below its first resonance.
Cockpit harmonics decrease too quickly. The structure and the slipstream can transmit stronger tones in an aircraft.

Blade forces use an estimated radial distribution. The unsteady load includes only one cycle per revolution.
The model omits higher inflow harmonics and slipstream impact on the wing and windscreen.
Tones are weak behind the propeller. Point forces can overestimate sound near the blade tips.

The model omits atmospheric absorption, reflected ground sound, and exhaust jet noise.
Compressor blade count, gas-generator speed, blade thickness, and canopy properties use estimates.
The vortex-noise method comes from helicopter rotors and has an accuracy of approximately 10 dB.
