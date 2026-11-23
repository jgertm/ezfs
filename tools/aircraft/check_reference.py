"""Check an aircraft's reference data: that it parses, cites its sources and agrees with itself.

    check_reference --documents documents.toml takeoff.toml climb.toml ...

The format is described in assets/aircraft/README.md. Every table must
cite a document and page; the checks a file declares next to its data
(monotonic columns, readings the handbook itself quotes, sums) must hold.
Exits non-zero and lists what failed.
"""

import argparse
import math
import sys
import tomllib

CHECK_KINDS = ("cross_check", "difference_check", "sum_check", "product_check", "row_sum_check")


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="check_reference", description=__doc__.split("\n")[0])
    parser.add_argument("--documents", required=True, help="TOML file describing the cited documents")
    parser.add_argument("files", nargs="+", help="reference data files")
    return parser.parse_args(argv)


def load(path):
    with open(path, "rb") as f:
        return tomllib.load(f)


def citation_problems(citation, documents):
    if not isinstance(citation, dict):
        return ["no citation"]
    problems = []
    if citation.get("document") not in documents:
        problems.append("cites unknown document {!r}".format(citation.get("document")))
    if not citation.get("page"):
        problems.append("citation has no page")
    return problems


def records(table):
    """The rows of a table as dicts."""
    return [dict(zip(table["columns"], row)) for row in table["rows"]]


def matching(table, where):
    return [r for r in records(table) if all(r[k] == v for k, v in where.items())]


def monotonic_problems(table, column, along, direction):
    """Rows where `column` fails to rise (or fall) with `along`, all other keys held fixed."""
    others = [k for k in table["keys"] if k != along]
    groups = {}
    for r in records(table):
        groups.setdefault(tuple(r[k] for k in others), []).append(r)
    problems = []
    for key, rows in groups.items():
        rows = sorted(rows, key=lambda r: r[along])
        for a, b in zip(rows, rows[1:]):
            if (b[column] - a[column]) * direction <= 0:
                problems.append("{} does not {} with {} at {} between {} and {}".format(
                    column, "increase" if direction > 0 else "decrease", along,
                    dict(zip(others, key)), a[along], b[along]))
    return problems


def table_problems(table, documents):
    problems = []
    for field in ("id", "title", "citation", "keys", "columns", "rows"):
        if field not in table:
            return ["missing {!r}".format(field)]
    problems += citation_problems(table["citation"], documents)
    columns = table["columns"]
    if not table["rows"]:
        problems.append("no rows")
    if any(len(row) != len(columns) for row in table["rows"]):
        return problems + ["a row does not have {} values".format(len(columns))]
    if not set(table["keys"]) <= set(columns):
        return problems + ["keys are not all columns"]
    for i, column in enumerate(columns):
        kinds = {isinstance(row[i], str) for row in table["rows"]}
        if len(kinds) > 1:
            problems.append("column {} mixes text and numbers".format(column))
        if any(isinstance(row[i], float) and not math.isfinite(row[i]) for row in table["rows"]):
            problems.append("column {} has a non-finite value".format(column))
    keys = [tuple(r[k] for k in table["keys"]) for r in records(table)]
    if len(set(keys)) != len(keys):
        problems.append("two rows share the same keys")
    for check in table.get("checks", []):
        column = check["column"]
        if "increases_with" in check:
            problems += monotonic_problems(table, column, check["increases_with"], 1)
        elif "decreases_with" in check:
            problems += monotonic_problems(table, column, check["decreases_with"], -1)
        elif "less_than" in check:
            problems += ["{} is not below {} in {}".format(column, check["less_than"], r)
                         for r in records(table) if not r[column] < r[check["less_than"]]]
        elif "not_greater_than" in check:
            problems += ["{} exceeds {} in {}".format(column, check["not_greater_than"], r)
                         for r in records(table) if not r[column] <= r[check["not_greater_than"]]]
        else:
            problems.append("unknown check {}".format(check))
    return problems


def lookup(table, where, interpolate, column):
    """The value of `column` in the row matching `where`, linearly interpolated along one key if asked."""
    rows = matching(table, where)
    if not interpolate:
        if len(rows) != 1:
            raise ValueError("{} rows match {}".format(len(rows), where))
        return rows[0][column]
    (key, x), = interpolate.items()
    rows = sorted(rows, key=lambda r: r[key])
    for a, b in zip(rows, rows[1:]):
        if a[key] <= x <= b[key]:
            return a[column] + (b[column] - a[column]) * (x - a[key]) / (b[key] - a[key])
    raise ValueError("{} = {} is outside the table".format(key, x))


def value_at(values, path):
    group, _, key = path.partition(".")
    return values[group][key]


def evaluate(kind, check, tables, values):
    """(actual, expected) for one declared check."""
    if kind == "cross_check":
        return lookup(tables[check["table"]], check["where"], check.get("interpolate"), check["column"]), check["expect"]
    if kind == "difference_check":
        table, column = tables[check["table"]], check["column"]
        return lookup(table, check["to"], None, column) - lookup(table, check["from"], None, column), check["expect"]
    if kind == "sum_check":
        return sum(value_at(values, p) for p in check["sum"]), value_at(values, check["equals"])
    if kind == "product_check":
        return math.prod(value_at(values, p) for p in check["product"]), value_at(values, check["equals"])
    if kind == "row_sum_check":
        table = tables[check["table"]]
        first = table["columns"][0]
        numeric = [c for c in table["columns"][1:]]
        row = lambda name: matching(table, {first: name})[0]
        worst = max(numeric, key=lambda c: abs(sum(row(n)[c] for n in check["rows"]) - row(check["equals"])[c]))
        return sum(row(n)[worst] for n in check["rows"]), row(check["equals"])[worst]
    raise ValueError(kind)


def main(argv):
    args = parse_args(argv)
    documents = load(args.documents)
    files = {path: load(path) for path in args.files}
    problems = []

    for name, document in documents.items():
        for field in ("title", "revision", "publisher"):
            if not document.get(field):
                problems.append("document {}: no {}".format(name, field))

    tables = {}
    for path, data in files.items():
        if not data.get("table") and not data.get("values"):
            problems.append("{}: holds no tables and no values".format(path))
        for table in data.get("table", []):
            label = "{}: table {}".format(path, table.get("id", "?"))
            if table.get("id") in tables:
                problems.append(label + ": id used twice")
            problems += ["{}: {}".format(label, p) for p in table_problems(table, documents)]
            tables[table.get("id")] = table
        for group, values in data.get("values", {}).items():
            problems += ["{}: values.{}: {}".format(path, group, p) for p in citation_problems(values.get("citation"), documents)]

    checked = 0
    for path, data in files.items():
        for kind in CHECK_KINDS:
            for check in data.get(kind, []):
                checked += 1
                try:
                    actual, expected = evaluate(kind, check, tables, data.get("values", {}))
                except (KeyError, ValueError, IndexError) as error:
                    problems.append("{}: {}: cannot evaluate: {!r}".format(path, check["what"], error))
                    continue
                if abs(actual - expected) > check["tolerance"] + 1e-9:
                    problems.append("{}: {}: got {:g}, expected {:g}".format(path, check["what"], actual, expected))

    rows = sum(len(t["rows"]) for t in tables.values())
    print("{} documents, {} files, {} tables, {} rows, {} cross-checks".format(
        len(documents), len(files), len(tables), rows, checked))
    for problem in problems:
        print("FAIL:", problem)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
