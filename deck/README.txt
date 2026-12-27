ezfs for the Steam Deck
======================

The archive contains the simulator, its scenery, and Chrome.

Start a flight
--------------

1. Switch to Desktop Mode.
2. Extract ezfs-deck.tar in Dolphin.
3. Run ezfs-deck/ezfs.
4. Press a gamepad button when the picture appears.

Chrome needs that button press before it can read the gamepad.
The simulator opens full screen. Use --windowed for a 1280 by 800 window.
Use Exit in the pause menu, Steam > Quit, or Alt+F4 to exit.

Add the simulator to Steam
--------------------------

1. Open Steam in Desktop Mode.
2. Select Games > Add a Non-Steam Game to My Library > Browse.
3. Select All Files.
4. Select ezfs in the extracted folder.
5. Select Add Selected Programs.
6. Open Library > Non-Steam in Gaming Mode.
7. Select the Gamepad template in the controller settings.

Use the left stick for pitch and roll. Use the right stick to move the camera.
Press Menu to pause. Open Controls in the pause menu to check the gamepad layout.
A joystick can operate at the same time. The device that you used last flies the aircraft.
Chrome reports only 32 buttons of a joystick. The native program reads all buttons.

Set the refresh rate
--------------------

The Deck OLED panel runs at 90 Hz. The simulator then holds 90, 45, or 30 frames per second.
It holds 90 only where the full picture with full detail permits it. In other places it holds 45.
Outside cities, the Deck needs approximately 16 ms for a frame. That is too slow for 90 and fast enough for 60.
The simulator cannot set the panel rate itself. Use the Steam setting for the game.

1. Start the simulator in Gaming Mode.
2. Press the Quick Access button (...).
3. Select Performance.
4. Enable Use per-game profile.
5. Set Refresh Rate to 60 Hz.

Steam uses the setting only while this game has focus. Other games keep their rates.
At 60 Hz, the simulator holds 60 or 30 frames per second.
The Deck's cost model predicts 60 instead of 45 over sparse country and over the bay.
It predicts 30 instead of 45 at low sun and at night. Cities stay at 30.
To hold 45 again, set Refresh Rate to 90 Hz.

Check a black screen
--------------------

1. Open Konsole in the extracted folder.
2. Run ./ezfs --check to show the libraries and the Chrome version.
3. Run ./ezfs --windowed --open chrome://gpu to inspect WebGPU and Vulkan.
4. Run ./ezfs --telemetry to show GPU and page activity.

Chrome writes chrome.log in ~/.local/share/ezfs. The server writes server.log in the same directory.
If the problem occurs only in Gaming Mode, disable the Steam overlay in Properties > General.
Use ./ezfs --help for the other options.
