"""Checks the words that a player sees (player-words.md).

A script (`lessons.md`) and the credits (`credits.json`) hold only such
words: the length of each sentence, the words, and in a script a colon in place
of a verb are checked. Of a Rust
source only the words are checked, in the string literals that can be a text.
"""

import argparse
import json
import re
import sys
from pathlib import Path

INSTRUCTION, DESCRIPTION = 20, 25  # words: ASD-STE100, rules 5.1 and 6.3
FAMILIES = "keys|mouse|pad|stick|touch|text"


def replaced(rules):
    """The words not to use, each with the one in its place."""
    table = rules.split("| Do not use | Use |\n|---|---|\n")[1]
    rows = re.match(r"(?:\|.*\n)+", table)[0].splitlines()
    return dict([cell.strip() for cell in row.strip("|").split("|")] for row in rows)


def script(text):
    return re.findall(rf"^(?:{FAMILIES}): (.+)$", text, re.M)


def credits(text):
    return [source[key] for source in json.loads(text)["sources"] for key in ("use", "changes") if key in source]


def literals(text):
    """The texts among the string literals of a source, but for its comments and
    its tests: a word in lower case is an identifier."""
    text = text.split("#[cfg(test)]\nmod ")[0]
    lines = (line for line in text.splitlines() if not line.lstrip().startswith(("//", "#")))
    return [found for line in lines for found in re.findall(r'"((?:[^"\\]|\\.)*)"', line) if " " in found or found[:1].isupper()]


def sentences(text):
    return re.split(r"(?<=[.!?:;])\s+", text)


def faults(text, most, table):
    long = [f"{len(s.split())} words, at most {most}: {s}" for s in sentences(text) if most and len(s.split()) > most]
    used = [f"'{word}', use '{other}': {text}" for word, other in table.items() if re.search(rf"\b{re.escape(word)}\b", text, re.I)]
    return long + used


def telegrams(text):
    """A colon in a sentence stands for a verb. A label has no full stop."""
    return [f"a colon in place of a verb: {text}"] if ": " in text and "." in text else []


def read(path):
    """The texts of a file, and the most words of a sentence there."""
    text = path.read_text(encoding="utf-8")
    if path.suffix == ".md":
        return script(text), INSTRUCTION
    if path.name == "credits.json":
        return credits(text), DESCRIPTION
    return [re.sub(r"\{[^{}]*\}", "", found) for found in literals(text)], None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rules", type=Path, required=True)
    parser.add_argument("files", type=Path, nargs="+")
    args = parser.parse_args()
    table = replaced(args.rules.read_text(encoding="utf-8"))
    said = []
    for path in args.files:
        texts, most = read(path)
        if most and not texts:
            sys.exit(f"{path}: no text found")
        said += [f"{path}: {fault}" for text in texts for fault in faults(text, most, table) + (telegrams(text) if path.suffix == ".md" else [])]
    sys.exit("\n".join(said) or None)


if __name__ == "__main__":
    main()
