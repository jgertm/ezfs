# Image limits

The hybrid renderer uses one sample per pixel for terrain, water, pavement, and sky.
It smooths their edges before it draws buildings, landmarks, bridges, and aircraft with four samples.
It draws far buildings with one sample: a cell where a pixel is 3.2 m or more at the buildings' detail.
By day, it averages a pixel of a far building with the pixels beside it if few of them are like it. Thus small houses crawl less, and larger buildings keep their edges.
The average becomes weaker after sunset. It stops when the Sun is 6° below the horizon, and then the edges can crawl more.
It also draws the large bodies of an airport with one sample: those four pixels or more across at the far end of the airport.
It draws the crowns of near trees with one sample: see the [tiles of trees](../assets/vegetation/README.md#tiles).
Thus the hybrid picture differs from the four-sample picture at the far buildings' edges. Elsewhere the two pictures are almost the same.
It draws lights with one sample. The `samples` setting also accepts `1` or `4` for the whole scene.

In the dark, the hybrid renderer draws the full scene with one sample per pixel and then smooths the edges.
The dark starts when the Sun is 12° below the horizon and no point in view has sunlight. It stops when the Sun is above 11° below the horizon.
A small lit window can then look harder or broken, and a thin part can have gaps. The setting `dark=hybrid` keeps the hybrid scene.

## Light and exposure

- Terrain detail below the heightfield resolution does not cast shadows. Distant terrain and the Moon do not cast shadows.
- Shadow maps limit the sharpness and range of shadows. One thin member can darken another.
- Buildings and landmarks cast shadows to 24 km from the camera. Each shadow map holds what can shade the picture.
- The coarsest map gets the buildings from a coarse level, within two texels of their shapes. The map before it uses a level within one texel. A block top can be lower than its tallest building.
- A building 8 m high or less, or 64 m² in plan or less, casts shadows to 5.4 km. Its shadow fades out between 4.3 km and 5.1 km.
- A building narrower than half a map texel casts no shadow in that map. In the coarsest map, the limit is twice that. Its shadow fades out where the finer map ends.
- The Oakland containers cast shadows to 5.4 km.
- Bridge and viaduct decks and trees cast shadows to 900 m. Their shadows fade out between 720 m and 855 m. The edge is visible at a low Sun.
- Ground plants cast no shadows.
- Landmark shadows get the solar penumbra from the mean distance of the nearby blockers. Coarse map texels limit its shape.
- A blocker that a coarse map omits gets no penumbra. Terrain and aircraft shadows omit the solar penumbra.
- The shadows on a plant less than eight pixels wide omit the solar penumbra.
- Ambient light at a landmark depends on its own geometry. Nearby terrain and other landmarks do not screen the sky.
- Exposure follows the whole image, also while scenery loads. The model omits slow dark adaptation. It responds to the mean brightness of a flashing light.
- With four samples, foreground ground can hide part of the glare around a runway light.
- Point lights use one glare model for all viewers. Road lamps illuminate the ground, but their heads do not appear as points.
- Road lights use mapped tags and rules for each road class. Their light passes through objects and does not illuminate landmarks.
- The floodlights of an apron illuminate the ground, the landmarks, and the aircraft on it. Buildings and aircraft do not block this light and cast no shadows in it. The renderer draws the floodlights of the two nearest airports.
- Windows come on one by one while the light of the sky on level ground falls from 500 lx to 16 lx. This range is a choice. The hours of a home follow the local sun at the camera, not the local clock.
- From far off and above, the lit windows of homes are points on the ground and not on the walls. The points begin where a pixel is 2 m to 4 m across.
- From less far, the lit windows of a wall are points in a grid that is fixed to the earth. The points thus stay when a block changes to its buildings. They are not at the places of the wall's own windows. As the aircraft comes nearer, the wall's own windows replace the points one by one.
- The light of homes is highest in the evening and falls overnight to the level that a satellite sees. The glow in the sky does not follow these hours.
- Light on distant land represents groups of lamps and windows. Near the ground, the points lie on a level surface.
- The lamp types of a city follow the shares of the United States in 2018. The type of a district is random. Car parks have no lamp type of their own.
- The point pattern loses some light at particular orientations of its grid. The sky glow omits multiple scattering and long horizontal light paths.
- Obstruction lights inherit position errors from the FAA data. Their intermediate levels follow rules.
- A point light shows only above the pilot threshold of ICAO Doc 9328, adapted to the image. The fade near the threshold is a rule. Stars omit the threshold.
- The aircraft's own lights have the glare that they have from 500 ft, if the camera is nearer than that. In the cockpit too, this is a choice: a real strobe dazzles the pilot more.
- If only a few lights have visible glare, the picture omits the faint glare that all other lights make together.
- An aircraft light within 80 m of the camera has a limit on its drawn brightness, so that it keeps its colour. The limit is a choice.
- Aircraft lights use minimum regulatory intensities and representative beams. They cast no shadows. The landing light does not illuminate the aircraft itself.

## Sky and clouds

- Haze has one aerosol type and one height profile for the scene. It omits humidity growth and high-altitude background aerosols.
- The atmosphere follows a sphere fitted at the camera. It uses a fixed ground reflectance and an approximate ozone profile.
- Haze between the camera and a surface uses a table of 32 by 32 directions fixed to the world. The directions are dense near the horizon and the Sun.
- The haze table is kept with the sky-view table. By day, a kept table can be up to 0.5% off the haze that it stands for. At night, a kept table can be up to one step of 255 off in the picture. Below clouds, the renderer makes the two tables for each frame.
- Land reads the haze table at its vertices. Open water reads it at each pixel, because its triangles are kilometres wide.
- The table's rays continue below sea level through air at sea-level density. Land beyond the sea-level point of a ray then gets smooth haze.
- Away from the Sun, the table has steps of up to 22 degrees in azimuth. Haze that the Moon lights can show these steps.
- Air transmits light at 16 wavelengths. Surfaces use three channels. The approximation for higher scattering orders assumes equal scattering in all directions.
- Refraction changes the apparent direction of the Sun and Moon. It does not bend sunlight through the scene or flatten the solar disc.
- The night sky omits the Milky Way, zodiacal light, and variable airglow. The Moon omits earthshine, eclipses, and the surge near full Moon.
- A solar eclipse uses the obscuration at the camera throughout the scene. Stars omit refraction and annual aberration.
- The clock approximates UT1 with UTC. It omits polar motion and uses a fixed TAI offset before 1972.
- METAR layers apply throughout the scene. Cumulus coverage uses the vertical footprint rather than the full sky visible to an observer.
- The cloud model omits fronts, icing, snow, hail, and lightning. Tower heights have a flat upper limit.
- Rain comes from the depth of a cloud. The measurements end at a top of 4 km, and a deeper cloud follows the same line.
- Rain falls straight down and does not evaporate. Below freezing, it is still rain. Wet ground looks dry.
- Drops on the canopy show only in the cockpit view. They end when the rain ends. They ignore the canopy frame.
- Cloud shapes use repeated noise textures, prescribed profiles, estimated droplet size, and a fixed optical depth for cirrus.
- Instrument visibility and the cloud image can differ near an edge. The CPU omits edge erosion and filters the noise at a different precision.
- City lights illuminate the clouds from directly below, as an average over an area as wide as the cloud is high. The light that the clouds return does not illuminate the ground or the water.
- Some districts send up too much light. The overcast over downtown San Francisco is 0.30 cd/m². Published measurements of urban overcasts end at 0.17 cd/m².
- Cloud illumination samples a limited distance towards the light. Diffuse light uses average layer cover. Ground shadows lack fine cloud detail.
- Narrow terrain gaps can disappear from the marine layer. The layer ends at the coarse heightfield boundary, about 61 km from the camera.
- The renderer reuses earlier cloud samples. Rapid changes can leave traces, and thin cloud edges can show grain.

The CPU calculates visibility at the aircraft and METAR groups above the ground below it.
The simulator shows visibility without a separate ceiling readout.

## Water and ground

- Wave slopes change the reflected light. The water surface stays flat. Crests do not hide distant objects.
- Waves shorter than 25 cm contribute only through their statistics. The model omits swell, shallow-water effects, and bottom visibility.
- The spectrum uses local wind and an estimate of fetch from the coarse heightfield. Outside that field it assumes fully developed waves.
- Slope statistics approximate a Gaussian distribution. Reflections can be too dark near the horizon and too bright below the aircraft.
- Foam follows high points. It does not drift or fade behind a breaking wave. Strong winds exceed the range of the whitecap measurements.
- Lakes, bays, and oceans share one open-ocean colour, salinity, and temperature. Water reflects the sky. It omits terrain, landmarks, aircraft, and individual stars.
- The reflection calculation samples a limited set of directions. It omits light that reflects from one wave to another.
- Seasonal ground colours use observations from 2004. The global images lack valley-scale detail. Three bands approximate the spectrum.
- The land reflects light as a matt surface. Its correction for slope can remove differences in vegetation on opposing slopes.
- Tidal flats and salt marshes lack distinct materials. The sky model uses constant ground reflectance, which can make haze too bright over dark land.

## Reach

The reach is the factor that moves the house fade and the building tile choice farther out. The controller in `render::scale` sets it in five steps from 1 to 1.25. At a reach of 1, a low building fades out between 12.8 m and 25.6 m for each pixel.

- The upper limit is 1.25 for all picture sizes. At 1.25, an 8 m house is half a pixel wide where its fade starts. The picture shows it there only as part of its block.
- Haze can set a lower limit. The page does not use a step if its houses fade out beyond the meteorological visibility. The page corrects that range for the aircraft height.
- The tile pyramid sets no limit. Level 11 and finer tiles hold all houses, and the root level covers all building data.
- The cost limit is the cost of a dense city at reach 1 on the same picture height. The cost is the number of tiles, the triangles, and the bytes of the tiles. The page estimates the cost from the tile metadata for each step. It uses the larger cost from the camera and from a point 10 s ahead on the track.
- The frame limit is the measured frame time. The page increases the reach only at full detail, at full picture size, and at the display rate.
- The page increases the reach by one step when the next step costs less than 0.8 of the budget. It decreases the reach immediately when the current step costs more than the budget. After a decrease for any reason, it waits 60 s before the next increase. It waits 120 s if the last decrease was less than 120 s before.
- The drawn reach moves to a new step in approximately 0.4 s. The fade moves with it ([frame rate](#frame-rate)).

## Frame rate

The controller in `render::scale` holds the display rate or a whole fraction of it, down to 30 frames per second.
A 90 Hz display thus gives 90, 45, or 30. A 60 Hz display gives 60 or 30.

- The program can tell the controller the display rates that it can set (`Input::Modes`). The controller then also uses the fractions of each of these rates.
- Up to 60, the controller keeps the highest rate that a picture of at least 0.75 of full size holds.
- Before the controller halves a rate up to 60, it decreases the detail and the picture size. The picture can then be as small as 0.625 of full size (`scale::SPARED`).
- That smaller picture is only for a rate above 45 and up to 60. The controller does not use it to hold 45 on a 90 Hz display.
- The picture size changes at once and the detail in seconds. The size thus comes back first, when the rate has room for it.
- A rate above 60 costs neither picture size nor detail. The controller uses it only when full size and full detail hold it with room.
- When frames miss a rate above 60, the controller uses the next lower rate. It waits 2 minutes before the next try, then up to 8 minutes if tries fail.
- A 90 Hz display thus holds 45 above a city. A 120 Hz display holds 60, because 60 divides 120.
- This rule applies only when the next lower rate is 45 or more. A 75 Hz display has only 37.5, so it keeps 75 with a smaller picture.
- A GPU can be slower at a lower rate, so only a try shows if a rate above 60 holds. A failed try takes 2 to 5 seconds.
- At a lower rate, the picture is as large as the rate permits.
- A GPU can decrease its clock at a lower rate. The controller measures this change before it tries a higher rate again.
- When three frames in a row are over the budget on the GPU, the controller decreases the picture size at once.
- A start does not wait for the complete picture. The controller decreases the picture size when the median GPU time of 30 frames is more than 1.4 of the budget (`scale::STARTING`). A GPU can be slower while the tiles load, so a smaller excess does not count. A browser without GPU timestamps waits for the complete picture.
- When more than one frame in 20 is late, the controller decreases the detail by one step.
- The drawn detail moves to a new step in approximately 3 s, by 12 % each second (`scale::eased`). Far objects change first. The controller then measures the new step.
- If no step down to the lowest detail saves time, the controller restores full detail. A heavier view can hide what one step saves.
- The native program keeps the last level in `fidelity.json`, in its data directory. The next flight starts at this level.
- `State::wanted` gives the display rate for the level. The program sets that rate.
- No program sets a display rate at this time. The browser cannot. Gamescope on the Steam Deck has no request for the rate of one program ([Deck guide](../deck/README.txt)).
- The native program makes the meshes of the ground on other threads ([meshing.rs](../app/src/meshing.rs)). It also prepares buildings, landmarks, and the shores of the ground there.
- A browser has one thread for all this work. A new tile can thus delay a frame there. A time limit for each frame is a possible correction.
- `//app:fidelity_test` replays a rise of the scale that the GPU of the Steam Deck cannot hold.
- `//app:headless_fidelity_test` flies panels of 60, 90, 120, and 144 Hz with and without display modes.

## Air Combat effects

[combat.rs](src/combat.rs) draws the balloons and zeppelins as meshes, and the tracers, fire, and smoke as flat sprites that face the camera.
The enemies are the aircraft of the player with a different paint, which its shader makes. Their propellers are sprites.
The sprites are in the pass of the propeller disc. They fade into the surfaces behind them.
A puff of smoke becomes thin when the camera is near it. This limits the number of sprites that fill the picture.
Free flight has none of these draws.

## Aircraft image

The blades of a main rotor pass too slowly to become an even disc in one frame.
The renderer thus draws an even disc below the streaks of the blades. Its density is that of a photograph with an exposure of 1/125 s.
The even disc has no phase, so it does not flicker. The shadow on the ground shows only the streaks.
The drawn propeller blades stay at their low pitch stop. The flight model can change blade pitch.
At an almost edge-on angle, the blurred disc is too thin. The four-sample mode can draw clouds over the disc.
