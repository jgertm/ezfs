"""When the Mac is idle, from what macOS prints."""

import unittest

from mac.worker import worker

# `pmset -g batt` and `pmset -g assertions` of macOS 27.
AC = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=23527523)\t100%; charged; 0:00 remaining present: true\n"
BATTERY = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=23527523)\t93%; discharging; 5:10 remaining present: true\n"
ASSERTIONS = """Assertion status system-wide:
   BackgroundTask                 0
   PreventUserIdleDisplaySleep    1
   PreventUserIdleSystemSleep     1
Listed by owning process:
   pid 512(caffeinate): [0x00009f7800018a2f] 00:00:03 PreventUserIdleSystemSleep named: "caffeinate command-line tool"
   pid 99526(caffeinate): [0x00083da300058892] 02:20:56 PreventUserIdleDisplaySleep named: "caffeinate command-line tool"
"""
VIDEO = '   pid 700(firefox): [0x0000a0c1000588f1] 00:01:12 PreventUserIdleDisplaySleep named: "video-playing"\n'


class Idle(unittest.TestCase):
    def state(self, batt=AC, more="", quiet=90.0):
        return worker.verdict(power=worker.on_power(batt), display=worker.display_held(ASSERTIONS + more), quiet=quiet)

    def test_a_mac_that_nobody_uses(self):
        # A caffeinate runs, of an action or in a shell.
        self.assertEqual(self.state(), "idle")

    def test_the_user_goes_first(self):
        self.assertEqual(self.state(quiet=0.2), "busy: the Mac is in use")
        self.assertEqual(self.state(more=VIDEO), "busy: a program keeps the display on")
        self.assertEqual(self.state(batt=BATTERY), "busy: on battery power")


if __name__ == "__main__":
    unittest.main()
