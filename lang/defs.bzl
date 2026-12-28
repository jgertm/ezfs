"""The languages of the game but for English."""

# The code that `?lang=` takes, and the name in a message. Each has its catalogue in `lang/<code>/`.
LANGUAGES = {
    "de": "German",
}

def language(code, name, sources):
    """The catalogue `<code>.txt` for the site and the pages' texts `<code>.json`, if no text is missing."""
    formal = native.glob([code + "/formal.words"], allow_empty = True)
    native.genrule(
        name = code,
        srcs = native.glob([code + "/*.txt"]) + formal + ["not-for-players.txt"] + sources,
        outs = [code + ".txt", code + ".json"],
        cmd = " ".join([
            "$(execpath :complete)",
            "--name",
            name,
            "--out $(execpath {}.txt)".format(code),
            "--pages-out $(execpath {}.json)".format(code),
            "--not-for-players $(execpath not-for-players.txt)",
        ] + ["--formal $(execpath {})".format(f) for f in formal] + [
            "--catalogue",
        ] + ["$(execpath {})".format(f) for f in native.glob([code + "/*.txt"])] + ["--"] + ["$(execpaths {})".format(s) for s in sources]),
        tools = [":complete"],
        visibility = ["//visibility:public"],
    )
    # Added to a home screen, the page starts in the language.
    native.genrule(
        name = code + "_manifest",
        srcs = ["//web:manifest.webmanifest"],
        outs = [code + ".webmanifest"],
        cmd = "sed 's|\"start_url\": \"/\"|\"lang\": \"{0}\", \"start_url\": \"/?lang={0}\"|' $< > $@ && grep -q 'lang={0}' $@".format(code),
    )
