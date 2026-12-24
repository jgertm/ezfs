//! Made-up sources, with what is dead in them and what is not.

use dead_code::{File, dead};

/// The names of what is dead in `files`, each a path and a text.
fn found(files: &[(&str, &str)]) -> Vec<String> {
    let files: Vec<File> = files.iter().map(|(path, text)| File { path: path.to_string(), text: text.to_string() }).collect();
    let mut found: Vec<String> = dead(&files).iter().map(|d| d.key()).collect();
    found.sort();
    found
}

/// A crate `a` with a library of `library`, and a program that uses it.
fn with_program(library: &str, program: &str) -> Vec<String> {
    found(&[("a/src/lib.rs", library), ("a/src/main.rs", program)])
}

#[test]
fn a_public_item_that_no_crate_uses_is_dead() {
    assert_eq!(with_program("pub fn used() {} pub fn unused() {}", "fn main() { a::used(); }"), ["a/src/lib.rs: fn unused"]);
}

#[test]
fn an_import_a_comment_and_a_word_in_a_string_are_no_use() {
    let program = "use a::{idle, Idle}; // idle()\n/* idle() /* idle() */ idle() */ fn main() { println!(\"idle Idle\"); }";
    assert_eq!(with_program("pub fn idle() {} pub struct Idle;", program), ["a/src/lib.rs: fn idle", "a/src/lib.rs: struct Idle"]);
}

#[test]
fn what_only_dead_code_uses_is_dead() {
    let library = "pub fn even(n: u32) -> bool { n == 0 || odd(n - 1) } fn odd(n: u32) -> bool { n != 0 && even(n - 1) }
        pub struct Idle; impl Idle { pub fn new() -> Idle { helper(); Idle } } impl Clone for Idle { fn clone(&self) -> Idle { Idle::new() } } fn helper() {}";
    assert_eq!(
        with_program(library, "fn main() {}"),
        ["a/src/lib.rs: fn even", "a/src/lib.rs: fn helper", "a/src/lib.rs: fn new", "a/src/lib.rs: fn odd", "a/src/lib.rs: struct Idle"]
    );
}

#[test]
fn what_a_live_type_does_for_a_trait_is_live() {
    let library = "pub struct Shown; impl std::fmt::Display for Shown { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { helper(f) } }
        fn helper(_: &mut std::fmt::Formatter) -> std::fmt::Result { Ok(()) }";
    assert!(with_program(library, "fn main() { print!(\"{}\", a::Shown); }").is_empty());
}

#[test]
fn a_field_is_no_use_of_a_function() {
    let library = "pub struct Wing { pub area: f64 } impl Wing { pub fn area(&self) -> f64 { 1.0 } pub fn span(&self) -> f64 { 1.0 } }";
    assert_eq!(with_program(library, "fn main() { let w: a::Wing = make(); w.span(); let _ = w.area; } fn make() -> a::Wing { todo!() }"), ["a/src/lib.rs: fn area"]);
}

#[test]
fn a_private_item_needs_a_use_in_its_own_module_or_below() {
    let files = [
        ("a/src/main.rs", "mod one; mod two; fn main() { one::go(); two::go(); } fn shared() {}"),
        ("a/src/one.rs", "mod below; pub fn go() { below::go() } fn seen() {} fn helper() {}"),
        ("a/src/one/below.rs", "pub fn go() { super::seen(); crate::shared(); }"),
        ("a/src/two.rs", "pub fn go() { helper() } fn helper() {}"),
    ];
    assert_eq!(found(&files), ["a/src/one.rs: fn helper"]);
}

#[test]
fn a_test_an_export_a_marked_item_and_a_name_in_an_attribute_are_live() {
    let library = "#[test] fn holds() { tested() } fn tested() {} #[wasm_bindgen] pub fn from_the_page() {} #[unsafe(no_mangle)] extern \"C\" fn sin() {}
        #[allow(dead_code)] fn kept() {} #[derive(Deserialize)] struct S { #[serde(default = \"seven\")] n: u32 } fn seven() -> u32 { 7 } static X: S = S { n: 1 }; #[used] static Y: &S = &X;";
    assert!(with_program(library, "fn main() {}").is_empty());
}

#[test]
fn the_lexer_is_not_misled() {
    let library = "pub fn used<'a>(c: char, x: &'a str) -> bool { let r#type = '\"'; c == '{' || c == '\\'' || x == r#\"}\"{\"# || x == \"\\\"}\" || r#type == c } pub const AFTER: u8 = b'}';";
    assert_eq!(with_program(library, "fn main() { a::used(' ', \"\"); }"), ["a/src/lib.rs: const AFTER"]);
}

#[test]
fn a_constant_in_a_format_is_used() {
    assert!(with_program("pub const NAME: &str = \"x\";", "use a::NAME; fn main() { println!(\"{NAME:>5}\"); }").is_empty());
}

#[test]
fn a_shader_lives_from_its_entry_points_and_from_names_in_rust() {
    let shader = "const USED = 1.0; const UNUSED = 2.0;
        fn lit() -> f32 {\n#if BRIGHT\n if true {\n#else\n if false {\n#endif\n return USED; } return 0.0; }
        fn unlit() -> f32 { return 0.0; }
        fn probed() -> f32 { return 0.0; }
        @fragment fn fs() -> @location(0) vec4f { return vec4f(lit()); }";
    let files = [("a/src/main.rs", "fn main() { compile(\"let x = probed();\") } fn compile(_: &str) {}"), ("render/shaders/x.wgsl", shader)];
    assert_eq!(found(&files), ["render/shaders/x.wgsl: const UNUSED", "render/shaders/x.wgsl: fn unlit"]);
}

#[test]
fn a_shader_function_can_start_in_each_branch() {
    let shader = "\n#if BRIGHT\n@fragment fn fs(@location(0) a: f32) -> @location(0) vec4f {\n#else\n@fragment fn fs() -> @location(0) vec4f {\n#endif\n return vec4f(lit()); }
        fn lit() -> f32 { return 1.0; }
        fn unlit() -> f32 { return 0.0; }";
    assert_eq!(found(&[("render/shaders/x.wgsl", shader)]), ["render/shaders/x.wgsl: fn unlit"]);
}

#[test]
fn a_function_with_a_foreign_interface_is_an_item() {
    assert_eq!(with_program("extern \"C\" fn idle() { helper() } fn helper() {}", "fn main() {}"), ["a/src/lib.rs: fn helper", "a/src/lib.rs: fn idle"]);
}

#[test]
fn a_file_that_nothing_names_is_dead() {
    let build = "rust_test(name = \"b\", srcs = [\"tests/b.rs\"])\n[rust_test(srcs = [\"tests/big_%s.rs\" % n]) for n in [\"c\"]]";
    let files = [
        ("a/BUILD.bazel", build),
        ("a/tests/b.rs", "#[path = \"../src/d.rs\"] mod d;"),
        ("a/tests/big_c.rs", ""),
        ("a/src/d.rs", ""),
        ("a/src/lost.rs", ""),
        // The Bazel file has these names, but not for these files.
        ("a/src/b.rs", ""),
        ("a/src/c.rs", ""),
        ("e/tests/b.rs", ""),
    ];
    assert_eq!(found(&files), ["a/src/b.rs: the file", "a/src/c.rs: the file", "a/src/lost.rs: the file", "e/tests/b.rs: the file"]);
}
