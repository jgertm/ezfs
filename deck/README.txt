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
Use Steam > Quit or Alt+F4 to exit.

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

Check a black screen
--------------------

1. Open Konsole in the extracted folder.
2. Run ./ezfs --check to show the libraries and the Chrome version.
3. Run ./ezfs --windowed --open chrome://gpu to inspect WebGPU and Vulkan.
4. Run ./ezfs --telemetry to show GPU and page activity.

Chrome writes chrome.log in ~/.local/share/ezfs. The server writes server.log in the same directory.
If the problem occurs only in Gaming Mode, disable the Steam overlay in Properties > General.
Use ./ezfs --help for the other options.
