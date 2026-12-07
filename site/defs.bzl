"""The index of a site's tars, made by the build (site/index.rs)."""

def tars_index(name, tars, out, **kwargs):
    """Writes `out`, the index of the tars of the label `tars`.

    Args:
      name: the rule's name.
      tars: a label of tars, at their paths from the site's root.
      out: the index's file.
      **kwargs: passed to the genrule.
    """
    native.genrule(
        name = name,
        srcs = [tars],
        outs = [out],
        cmd = "$(execpath //site:index) --out $@ --read $(execpaths {0}) --as $(rootpaths {0})".format(tars),
        tools = ["//site:index"],
        **kwargs
    )
