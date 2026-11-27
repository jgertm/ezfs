//! An aircraft's published reference data, as transcribed in its
//! `reference/*.toml` (see assets/aircraft/README.md for the format).

use std::path::Path;

use toml::{Table as Toml, Value};

pub struct Reference {
    pub tables: Vec<Table>,
    /// Every file's `[values.<group>]`, by group.
    pub values: Toml,
}

pub struct Table {
    pub id: String,
    pub conditions: Toml,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

/// One row of a table.
#[derive(Clone, Copy)]
pub struct Row<'a> {
    table: &'a Table,
    cells: &'a [Value],
}

fn number(v: &Value) -> Option<f64> {
    v.as_float().or(v.as_integer().map(|i| i as f64))
}

impl Reference {
    /// Reads every data file in a directory.
    pub fn load(dir: impl AsRef<Path>) -> Reference {
        let dir = dir.as_ref();
        let mut paths: Vec<_> = std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .map(|entry| entry.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        paths.sort();
        let mut reference = Reference { tables: Vec::new(), values: Toml::new() };
        for path in paths {
            let text = std::fs::read_to_string(&path).unwrap();
            let file: Toml = toml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            for t in file.get("table").and_then(Value::as_array).into_iter().flatten() {
                let strings = |key: &str| {
                    t[key].as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect()
                };
                reference.tables.push(Table {
                    id: t["id"].as_str().unwrap().into(),
                    conditions: t.get("conditions").and_then(Value::as_table).cloned().unwrap_or_default(),
                    columns: strings("columns"),
                    rows: t["rows"].as_array().unwrap().iter().map(|r| r.as_array().unwrap().clone()).collect(),
                });
            }
            for (group, values) in file.get("values").and_then(Value::as_table).into_iter().flatten() {
                reference.values.insert(group.clone(), values.clone());
            }
        }
        reference
    }

    pub fn table(&self, id: &str) -> &Table {
        self.find(id).unwrap_or_else(|| panic!("no table {id:?}"))
    }

    /// The table `id`, if the data has one.
    pub fn find(&self, id: &str) -> Option<&Table> {
        self.tables.iter().find(|t| t.id == id)
    }

    /// A number under `[values.<group>]`.
    pub fn value(&self, group: &str, key: &str) -> f64 {
        number(&self.values[group][key]).unwrap_or_else(|| panic!("{group}.{key} is not a number"))
    }
}

impl Table {
    pub fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.rows.iter().map(move |cells| Row { table: self, cells })
    }

    /// A number among the table's conditions.
    pub fn condition(&self, key: &str) -> f64 {
        number(&self.conditions[key]).unwrap_or_else(|| panic!("{}: condition {key} is not a number", self.id))
    }

    /// The one row whose columns have the given values.
    pub fn row(&self, matching: &[(&str, f64)]) -> Row<'_> {
        self.rows()
            .find(|r| matching.iter().all(|(column, value)| (r.get(column) - value).abs() < 1e-9))
            .unwrap_or_else(|| panic!("{}: no row with {matching:?}", self.id))
    }

    /// Column `y` at `x` of column `along`, interpolated linearly among
    /// the rows that pass `keep`, which must be sorted by `along`.
    pub fn interpolate(&self, keep: impl Fn(&Row) -> bool, along: &str, x: f64, y: &str) -> f64 {
        let rows: Vec<Row> = self.rows().filter(|r| keep(r)).collect();
        let pair = rows
            .windows(2)
            .find(|w| (w[0].get(along)..=w[1].get(along)).contains(&x))
            .unwrap_or_else(|| panic!("{}: {along} = {x} is outside the table", self.id));
        let (x0, x1) = (pair[0].get(along), pair[1].get(along));
        pair[0].get(y) + (pair[1].get(y) - pair[0].get(y)) * (x - x0) / (x1 - x0)
    }
}

impl Row<'_> {
    fn cell(&self, column: &str) -> &Value {
        let i = self
            .table
            .columns
            .iter()
            .position(|c| c == column)
            .unwrap_or_else(|| panic!("{}: no column {column:?}", self.table.id));
        &self.cells[i]
    }

    pub fn get(&self, column: &str) -> f64 {
        number(self.cell(column)).unwrap_or_else(|| panic!("{}: {column} is not a number", self.table.id))
    }

    pub fn text(&self, column: &str) -> &str {
        self.cell(column).as_str().unwrap_or_else(|| panic!("{}: {column} is not text", self.table.id))
    }
}
