"""A drawer reads no aircraft but its own, whatever the program and the
data of the world come to depend on: a change to one aircraft then draws
only its own pictures again (README.md)."""

import argparse


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--labels", type=argparse.FileType(), required=True, help="the labels under //assets/aircraft/ that the drawer depends on")
    parser.add_argument("--aircraft", help="the id of its aircraft")
    args = parser.parse_args()
    found = {label.split(":")[0].rpartition("/")[2] for label in args.labels.read().split()}
    assert found == ({args.aircraft} if args.aircraft else set()), f"the drawer depends on the aircraft {sorted(found)}"


if __name__ == "__main__":
    main()
