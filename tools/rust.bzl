"""Rustc flags that the crates compiled most often share."""

# In a development build rustc optimises a crate's code units apart and
# then once more together (thin local LTO): a third of the time a large
# crate takes to compile, for code that the tests run no faster. A build
# with -c opt keeps it.
DEVELOPMENT = select({
    "//tools:opt": [],
    "//conditions:default": ["-Clto=off"],
})
