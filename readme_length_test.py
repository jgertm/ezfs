"""Check the size of the main README."""

from pathlib import Path
import sys


def main():
    words = len(Path(sys.argv[1]).read_text(encoding="utf-8").split())
    if words > 1200:
        sys.exit(f"README.md contains {words} words. Keep it within 1200 words.")


if __name__ == "__main__":
    main()
