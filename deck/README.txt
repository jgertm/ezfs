flightsim for the Steam Deck
============================

Everything is in this folder: the simulator, its scenery, and a Chrome
to run it in. Nothing is downloaded and nothing is installed.

Starting it
-----------

In Desktop Mode, unpack the archive anywhere (Dolphin: right-click,
Extract, or in Konsole: tar xf flightsim-deck.tar) and run

    flightsim-deck/flightsim

It starts full screen. Steam's button and Quit, or Alt+F4 in Desktop
Mode, end it. With --windowed it opens a 1280x800 window instead.

Adding it to Steam
------------------

1. In Desktop Mode open Steam, then Games > Add a Non-Steam Game to My
   Library > Browse. Set the file type to All Files, pick the
   flightsim program in the unpacked folder, and Add Selected Programs.
2. In Gaming Mode it is under Library > Non-Steam.
3. Its controller layout should be Steam's "Gamepad" template: if the
   trackpads or sticks move a mouse, open the controller settings
   while it runs and choose Gamepad.

Controls
--------

Press any button once when the picture appears: Chrome shows the
controls to the page only after a press.

    left stick             pitch and roll
    right stick left/right rudder and nose wheel
    R2 / L2                throttle up / down
    L1 / R1                flaps up / down a notch
    A                      brakes, while held
    Y                      camera
    X                      start on final
    Menu (three lines)     pause
    View (two squares)     start afresh on the runway
    d-pad up / down        trim nose down / up
    d-pad left             gear up, down
    d-pad right            airbrake out, in
    L3 / R3 (sticks in)    aileron trim left / right
    B                      show the controls

The menus (the keys L for the aircraft, I the airport, O the weather,
B weight and balance), the lights (N, H), fuel (K) and sound (J) are
on the keyboard only: Steam+X brings up the on-screen one, or bind the
back buttons to those keys in Steam's controller settings.

When the screen stays black
---------------------------

In Desktop Mode, in Konsole, in the unpacked folder:

    ./flightsim --telemetry     the GPU and what the page did, printed
                                each second
    ./flightsim --windowed --open chrome://gpu
                                what Chrome makes of the GPU: look for
                                WebGPU and Vulkan
    ./flightsim --check         which libraries come from this folder,
                                and Chrome's version

Chrome's output is in ~/.local/share/flightsim/chrome.log and the
server's in ~/.local/share/flightsim/server.log. If it works in Desktop
Mode but not in Gaming Mode, turn the Steam overlay off for it
(Properties > General). ./flightsim --help lists the rest.

Everything it keeps (Chrome's profile, the logs, telemetry) is in
~/.local/share/flightsim; nothing is written into this folder.
