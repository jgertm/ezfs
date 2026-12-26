"""The aircraft the build offers, by the names of their directories."""

# Add an aircraft here and nowhere else: the page, the sites, the tests, the
# cockpit panels and the comparisons take this list. The first is the
# default. To change the default, also change its files in START and
# start_sized of web/BUILD.bazel, which the loading bar counts.
FLEET = [
    "c172sp",
    "pa28",
    "sr22",
    "pc21",
    "f4u",
    "bf109",
    "t38a",
    "b738",
    "crj7",
    "r22",
]
