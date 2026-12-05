//! Shader variants, and how large a shader is.
//!
//! The renderer builds its scene's shaders twice: once to draw, and once
//! to count how much of the picture each draw shades (`Counting` in
//! gpu.rs), where every fragment writes 1 instead of its colour. The few
//! lines that differ are marked in the WGSL with three directives, each
//! alone on its line:
//!
//! ```text
//! #if NAME
//! ... kept when NAME is defined ...
//! #else
//! ... kept when it is not ...
//! #endif
//! ```
//!
//! `#else` is optional and blocks nest. That is all there is: no values,
//! no expressions, no includes. The names in use are listed where they
//! are defined, in `gpu::defines`.

/// Returns `source` with the blocks for names not in `defined` blanked
/// out. Lines are blanked, not removed, so that the line numbers in a
/// compiler's error still point into the file as written.
pub fn preprocess(source: &str, defined: &[&str]) -> Result<String, String> {
    // For every block that is open: whether its lines are kept, and
    // whether its `#else` has been seen.
    let mut open: Vec<(bool, bool)> = Vec::new();
    let mut out = String::with_capacity(source.len());
    for (number, line) in source.lines().enumerate() {
        let at = |message: &str| format!("line {}: {message}", number + 1);
        let mut words = line.split_whitespace();
        let directive = words.next().filter(|word| word.starts_with('#'));
        match directive {
            Some("#if") => {
                let name = words.next().ok_or_else(|| at("#if needs a name"))?;
                open.push((defined.contains(&name), false));
            }
            Some("#else") => {
                let (keep, seen) = open.last_mut().ok_or_else(|| at("#else without #if"))?;
                if *seen {
                    return Err(at("a second #else"));
                }
                (*keep, *seen) = (!*keep, true);
            }
            Some("#endif") => {
                open.pop().ok_or_else(|| at("#endif without #if"))?;
            }
            Some(other) => return Err(at(&format!("unknown directive {other}"))),
            None => {
                if open.iter().all(|(keep, _)| *keep) {
                    out.push_str(line);
                }
            }
        }
        out.push('\n');
    }
    if open.is_empty() {
        Ok(out)
    } else {
        Err("#if without #endif".into())
    }
}

/// `source` with only what `entries` reach: every declaration at the
/// module's top level that no entry point calls, reads or names,
/// directly or through another, is taken out, and so are the comments.
/// Line breaks are kept, so that a compiler's error still points into
/// the files as written.
///
/// A draw's shader is put together from whole files, `common.wgsl` and
/// the atmosphere's and the clouds' among them, of which an entry point
/// uses a little: a start gave the browser 6.5 MB of WGSL, 130 to 230 kB
/// a pipeline, to parse and check (README, "Making the pipelines").
/// What is kept is the same program: names at the top of a module are
/// unique, so every name kept still means what it meant. A name is
/// taken as used wherever it is written, a member's or a local's
/// too: that keeps more than is needed, never less.
pub fn shake(source: &str, entries: &[&str]) -> String {
    let bytes = source.as_bytes();
    // The comments, and every word and mark outside them.
    let mut comments: Vec<std::ops::Range<usize>> = Vec::new();
    let mut tokens: Vec<(usize, &str)> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let c = bytes[at];
        if source[at..].starts_with("//") {
            let end = source[at..].find('\n').map_or(bytes.len(), |n| at + n);
            comments.push(at..end);
            at = end;
        } else if source[at..].starts_with("/*") {
            // Block comments nest.
            let (start, mut depth) = (at, 0);
            while at < bytes.len() {
                if source[at..].starts_with("/*") {
                    depth += 1;
                    at += 2;
                } else if source[at..].starts_with("*/") {
                    depth -= 1;
                    at += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    at += 1;
                }
            }
            comments.push(start..at);
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let end = at + source[at..].find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_')).unwrap_or(bytes.len() - at);
            tokens.push((at, &source[at..end]));
            at = end;
        } else if c.is_ascii_digit() {
            // A number, with its suffix or its exponent's letter: not a name.
            at += source[at..].find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '.')).unwrap_or(bytes.len() - at);
        } else if c.is_ascii_whitespace() {
            at += 1;
        } else {
            tokens.push((at, &source[at..at + 1]));
            at += 1;
        }
    }

    // The declarations at the top level: where each is, its name if it
    // has one, and the words in it.
    struct Declaration<'a> {
        span: std::ops::Range<usize>,
        name: Option<&'a str>,
        words: Vec<&'a str>,
    }
    let mut declarations: Vec<Declaration> = Vec::new();
    let mut n = 0;
    while n < tokens.len() {
        let start = tokens[n].0;
        let (mut depth, mut braced, mut kind, mut name) = (0i32, false, None, None);
        let mut words = Vec::new();
        let mut end = source.len();
        let mut expect_name = false;
        let mut template = 0;
        while n < tokens.len() {
            let (place, token) = tokens[n];
            n += 1;
            let word = token.as_bytes()[0].is_ascii_alphabetic() || token.as_bytes()[0] == b'_';
            match token {
                "(" | "[" | "{" => {
                    depth += 1;
                    braced |= token == "{";
                }
                ")" | "]" | "}" => depth -= 1,
                "<" if expect_name => template += 1,
                ">" if expect_name && template > 0 => template -= 1,
                _ => {}
            }
            if word {
                // The first word outside an attribute is what is declared.
                let in_attribute = n >= 2 && tokens[n - 2].1 == "@";
                if kind.is_none() && depth == 0 && !in_attribute {
                    kind = Some(token);
                    expect_name = matches!(token, "fn" | "struct" | "const" | "override" | "alias" | "var");
                } else if expect_name && template == 0 {
                    name = Some(token);
                    expect_name = false;
                } else {
                    words.push(token);
                }
            }
            let closes = token == "}" && depth == 0 && braced && matches!(kind, Some("fn" | "struct"));
            if (token == ";" && depth == 0) || closes {
                end = place + 1;
                if closes && tokens.get(n).is_some_and(|t| t.1 == ";") {
                    end = tokens[n].0 + 1;
                    n += 1;
                }
                break;
            }
        }
        declarations.push(Declaration { span: start..end, name, words });
    }

    // What the entry points reach. What declares nothing by a name (an
    // `enable`, a `const_assert`) is kept, and what it names.
    let by_name: std::collections::HashMap<&str, usize> = declarations.iter().enumerate().filter_map(|(i, d)| d.name.map(|name| (name, i))).collect();
    let mut kept = vec![false; declarations.len()];
    let mut todo: Vec<usize> = declarations.iter().enumerate().filter(|(_, d)| d.name.is_none_or(|name| entries.contains(&name))).map(|(i, _)| i).collect();
    while let Some(i) = todo.pop() {
        if std::mem::replace(&mut kept[i], true) {
            continue;
        }
        todo.extend(declarations[i].words.iter().filter_map(|word| by_name.get(word)).filter(|&&j| !kept[j]));
    }

    // Everything but the line breaks of what is not kept, and of the
    // comments.
    let mut dropped: Vec<std::ops::Range<usize>> = declarations.iter().zip(&kept).filter(|(_, kept)| !**kept).map(|(d, _)| d.span.clone()).chain(comments).collect();
    dropped.sort_by_key(|r| r.start);
    let mut out = String::with_capacity(source.len() / 4);
    let mut from = 0;
    for range in dropped {
        if range.start < from {
            // A comment inside a declaration dropped already.
            let end = range.end.max(from);
            out.extend(source[from.min(end)..end].chars().filter(|&c| c == '\n'));
            from = end;
            continue;
        }
        out.push_str(&source[from..range.start]);
        out.extend(source[range.clone()].chars().filter(|&c| c == '\n'));
        from = range.end;
    }
    out.push_str(&source[from..]);
    // What is left of a line once its comment is gone.
    out.lines().map(str::trim_end).collect::<Vec<_>>().join("\n") + "\n"
}

/// How large a fragment shader is.
///
/// Counted from the shader as naga reads it, not measured: a number that
/// is the same on every machine and grows when the shader does. Each
/// function is counted in full wherever it is called, both sides of
/// every branch are counted, and a loop's body is counted once however
/// often it runs. A GPU's compiler will do better than that in places
/// and the loop will cost more, so this ranks shaders and shows growth;
/// it is not a time. What a fragment does run, loops and all, is counted
/// by drawing (`instrument`, and `Counting` in gpu.rs).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FragmentCost {
    /// Arithmetic, comparisons, selections, built-in functions,
    /// derivatives and texture reads.
    pub operations: u32,
    /// Of those, the texture samples and loads.
    pub texture_reads: u32,
    /// Of the operations, those outside every loop: what a fragment runs
    /// whatever its loops do.
    pub unlooped: u32,
}

/// What one expression costs: operations, and of them texture reads.
#[cfg(feature = "naga")]
fn expression_cost(expression: &naga::Expression) -> (u32, u32) {
    use naga::Expression as E;
    match expression {
        E::ImageSample { .. } | E::ImageLoad { .. } => (1, 1),
        E::Unary { .. }
        | E::Binary { .. }
        | E::Select { .. }
        | E::Derivative { .. }
        | E::Relational { .. }
        | E::Math { .. }
        | E::As { .. } => (1, 0),
        _ => (0, 0),
    }
}

#[cfg(feature = "naga")]
/// The cost of each function of a module: everything once, and what is
/// outside its loops.
struct Costs<'a> {
    module: &'a naga::Module,
    /// By function: (operations, texture reads, operations outside loops).
    known: std::collections::HashMap<naga::Handle<naga::Function>, (u32, u32, u32)>,
}

#[cfg(feature = "naga")]
impl Costs<'_> {
    fn function(&mut self, handle: naga::Handle<naga::Function>) -> (u32, u32, u32) {
        if let Some(cost) = self.known.get(&handle) {
            return *cost;
        }
        // WGSL has no recursion, so this ends.
        let function = &self.module.functions[handle];
        let cost = (self.block(function, &function.body, true), self.block(function, &function.body, false));
        let cost = (cost.0.0, cost.0.1, cost.1.0);
        self.known.insert(handle, cost);
        cost
    }

    /// What a block costs: with `loops`, everything in it once; without,
    /// only what is outside its loops, and outside its callees' loops.
    fn block(&mut self, function: &naga::Function, block: &naga::Block, loops: bool) -> (u32, u32) {
        use naga::Statement as S;
        let mut cost = (0, 0);
        let mut add = |(operations, texture_reads): (u32, u32)| {
            cost.0 += operations;
            cost.1 += texture_reads;
        };
        for statement in block.iter() {
            match statement {
                S::Emit(range) => {
                    for handle in range.clone() {
                        add(expression_cost(&function.expressions[handle]));
                    }
                }
                S::Call { function: callee, .. } => {
                    let (operations, texture_reads, unlooped) = self.function(*callee);
                    add(if loops { (operations, texture_reads) } else { (unlooped, 0) });
                }
                S::Block(inner) => add(self.block(function, inner, loops)),
                S::If { accept, reject, .. } => {
                    add(self.block(function, accept, loops));
                    add(self.block(function, reject, loops));
                }
                S::Switch { cases, .. } => {
                    for case in cases {
                        add(self.block(function, &case.body, loops));
                    }
                }
                S::Loop { body, continuing, .. } if loops => {
                    add(self.block(function, body, true));
                    add(self.block(function, continuing, true));
                }
                _ => {}
            }
        }
        cost
    }

    /// What one trip of a loop runs that no loop inside it counts.
    fn trip(&mut self, function: &naga::Function, body: &naga::Block, continuing: &naga::Block) -> u32 {
        self.block(function, body, false).0 + self.block(function, continuing, false).0
    }
}

#[cfg(feature = "naga")]
fn fragment_entry<'a>(module: &'a naga::Module, name: &str) -> Option<&'a naga::EntryPoint> {
    module.entry_points.iter().find(|entry| entry.stage == naga::ShaderStage::Fragment && entry.name == name)
}

/// The size of a module's fragment shader `name`, or None if it has
/// none of that name.
#[cfg(feature = "naga")]
pub fn fragment_cost(module: &naga::Module, name: &str) -> Option<FragmentCost> {
    let entry = fragment_entry(module, name)?;
    let mut costs = Costs { module, known: Default::default() };
    let (operations, texture_reads) = costs.block(&entry.function, &entry.function.body, true);
    let (unlooped, _) = costs.block(&entry.function, &entry.function.body, false);
    Some(FragmentCost { operations, texture_reads, unlooped })
}

/// The name of the counter `instrument` adds to, which common.wgsl
/// declares when counting.
pub const COUNTER: &str = "count_work";

/// `source` with a count of what its loops run: at the head of every
/// loop's body, `count_work += K;`, K being what one trip runs that no
/// loop inside it counts (as `FragmentCost` counts it). A fragment that
/// has run then holds in `count_work` all it ran inside loops, which
/// with `FragmentCost::unlooped` is all it ran. A source that does not
/// declare `count_work` (`COUNTER`) is given back as it is; what is put
/// in keeps every line where it was.
#[cfg(feature = "naga")]
pub fn instrument(source: &str) -> Result<String, String> {
    Ok(insert(source, &counters(source)?))
}

/// Where `instrument` puts its counts in `source`, and what each adds:
/// a place in the source, bytes from its start, and a trip's cost.
/// Working this out reads the shader as naga does; putting them in
/// (`insert`) does not, and a page built without naga is given them
/// (`Prepared`).
#[cfg(feature = "naga")]
pub fn counters(source: &str) -> Result<Vec<(usize, u32)>, String> {
    let module = naga::front::wgsl::parse_str(source).map_err(|e| e.emit_to_string(source))?;
    // A shader that writes no count, outside the counted pass, is left
    // as it is.
    if !module.global_variables.iter().any(|(_, global)| global.name.as_deref() == Some(COUNTER)) {
        return Ok(Vec::new());
    }
    let mut costs = Costs { module: &module, known: Default::default() };
    let mut inserts: Vec<(usize, u32)> = Vec::new();

    fn walk(costs: &mut Costs, function: &naga::Function, block: &naga::Block, source: &str, inserts: &mut Vec<(usize, u32)>) -> Result<(), String> {
        use naga::Statement as S;
        for (statement, span) in block.span_iter() {
            match statement {
                S::Loop { body, continuing, .. } => {
                    let start = span.to_range().ok_or("a loop without a place in the source")?.start;
                    // `loop {`: the body is the braces after the word. A
                    // `for` or a `while` is a loop whose body ends with the
                    // block written, after the condition's test.
                    let open = if source[start..].starts_with("loop") {
                        source[start..].find('{').map(|n| start + n)
                    } else {
                        body.span_iter().filter(|(s, _)| matches!(s, S::Block(_))).last().and_then(|(_, span)| span.to_range()).map(|r| r.start)
                    };
                    let open = open.filter(|&at| source.as_bytes().get(at) == Some(&b'{')).ok_or_else(|| format!("the body of the loop at byte {start} was not found"))?;
                    inserts.push((open + 1, costs.trip(function, body, continuing)));
                    walk(costs, function, body, source, inserts)?;
                    walk(costs, function, continuing, source, inserts)?;
                }
                S::Block(inner) => walk(costs, function, inner, source, inserts)?,
                S::If { accept, reject, .. } => {
                    walk(costs, function, accept, source, inserts)?;
                    walk(costs, function, reject, source, inserts)?;
                }
                S::Switch { cases, .. } => {
                    for case in cases {
                        walk(costs, function, &case.body, source, inserts)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    for (_, function) in module.functions.iter() {
        walk(&mut costs, function, &function.body, source, &mut inserts)?;
    }
    for entry in &module.entry_points {
        walk(&mut costs, &entry.function, &entry.function.body, source, &mut inserts)?;
    }
    inserts.sort_unstable();
    inserts.dedup_by_key(|(at, _)| *at);
    Ok(inserts)
}

/// `source` with a count added at each of `counters`' places.
pub fn insert(source: &str, counters: &[(usize, u32)]) -> String {
    let mut out = String::with_capacity(source.len() + counters.len() * 32);
    let mut from = 0;
    for &(at, trip) in counters {
        out.push_str(&source[from..at]);
        out.push_str(&format!(" {COUNTER} += {trip}.0;"));
        from = at;
    }
    out.push_str(&source[from..]);
    out
}

/// What the build worked out of the shaders for a page built without
/// naga (the `naga` feature off: `//render:render_lean`): for each draw,
/// drawn and counted, how large its fragment shader is and where its
/// loops' counts go. A page with naga reads all of that from the
/// shaders itself, each time it starts, and checks them as it does;
/// that is a megabyte of the page's code and half a second of its
/// start. The shaders a page is built with were
/// checked when it was built (`gpu::tests`).
///
/// As text, a line a shader, tabs between: its draw's name, `drawn` or `counted`, a
/// print of the source it is of (`print`), the three numbers of its
/// `FragmentCost`, and the counters as `place:cost`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prepared {
    shaders: std::collections::BTreeMap<(String, bool), PreparedShader>,
}

/// One shader of `Prepared`.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedShader {
    /// `print` of the source before its counts are put in.
    pub print: u64,
    pub cost: FragmentCost,
    pub counters: Vec<(usize, u32)>,
}

/// A print of a source, to tell that what was prepared is of it: the
/// 64-bit FNV-1a hash of its bytes.
pub fn print(source: &str) -> u64 {
    source.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ byte as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

impl Prepared {
    pub fn insert(&mut self, draw: &str, counted: bool, shader: PreparedShader) {
        self.shaders.insert((draw.to_string(), counted), shader);
    }

    pub fn get(&self, draw: &str, counted: bool) -> Option<&PreparedShader> {
        self.shaders.get(&(draw.to_string(), counted))
    }

    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for ((draw, counted), shader) in &self.shaders {
            let counters: Vec<String> = shader.counters.iter().map(|(at, trip)| format!("{at}:{trip}")).collect();
            text.push_str(&format!(
                "{draw}\t{}\t{:016x}\t{}\t{}\t{}\t{}\n",
                if *counted { "counted" } else { "drawn" },
                shader.print,
                shader.cost.operations,
                shader.cost.texture_reads,
                shader.cost.unlooped,
                counters.join(","),
            ));
        }
        text
    }

    pub fn from_text(text: &str) -> Result<Prepared, String> {
        let mut prepared = Prepared::default();
        for line in text.lines() {
            let bad = || format!("not a prepared shader: {line}");
            let words: Vec<&str> = line.split('\t').collect();
            let &[draw, which, print, operations, texture_reads, unlooped, counters] = words.as_slice() else {
                return Err(bad());
            };
            let number = |word: &str| word.parse::<u32>().map_err(|_| bad());
            let counted = match which {
                "counted" => true,
                "drawn" => false,
                _ => return Err(bad()),
            };
            let counters = counters
                .split(',')
                .filter(|pair| !pair.is_empty())
                .map(|pair| {
                    let (at, trip) = pair.split_once(':').ok_or_else(bad)?;
                    Ok((at.parse::<usize>().map_err(|_| bad())?, number(trip)?))
                })
                .collect::<Result<Vec<_>, String>>()?;
            let shader = PreparedShader {
                print: u64::from_str_radix(print, 16).map_err(|_| bad())?,
                cost: FragmentCost { operations: number(operations)?, texture_reads: number(texture_reads)?, unlooped: number(unlooped)? },
                counters,
            };
            prepared.insert(draw, counted, shader);
        }
        Ok(prepared)
    }
}

#[cfg(test)]
mod tests {
    use super::{FragmentCost, Prepared, PreparedShader, fragment_cost, instrument, preprocess, shake};

    #[test]
    fn what_is_prepared_is_read_back_as_written() {
        let mut prepared = Prepared::default();
        let cost = FragmentCost { operations: 120, texture_reads: 3, unlooped: 40 };
        prepared.insert("terrain", true, PreparedShader { print: super::print("fn f() {}"), cost, counters: vec![(17, 5), (230, 12)] });
        prepared.insert("sun shadow", false, PreparedShader { print: 7, cost: FragmentCost::default(), counters: Vec::new() });
        assert_eq!(Prepared::from_text(&prepared.to_text()), Ok(prepared));
        assert!(Prepared::from_text("terrain\tdrawn").is_err());
    }

    fn cost(source: &str) -> Option<FragmentCost> {
        fragment_cost(&naga::front::wgsl::parse_str(source).expect("valid WGSL"), "fs")
    }

    #[test]
    fn a_fragment_shader_is_counted_with_what_it_calls() {
        // A multiplication here, and in `twice` an addition, each time
        // it is called; one texture load.
        let source = "
            @group(0) @binding(0) var image: texture_2d<f32>;
            fn twice(x: f32) -> f32 { return x + x; }
            @vertex fn vs() -> @builtin(position) vec4f { return vec4f(sin(1.0) * 2.0); }
            @fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
                let texel = textureLoad(image, vec2i(0), 0);
                return texel * twice(twice(at.x));
            }";
        assert_eq!(cost(source), Some(FragmentCost { operations: 4, texture_reads: 1, unlooped: 4 }));
        assert_eq!(cost("@vertex fn vs() -> @builtin(position) vec4f { return vec4f(0.0); }"), None);
    }

    #[test]
    fn branches_and_loops_are_counted_once() {
        let source = "
            fn f(x: f32) -> f32 { return sqrt(x); }
            @fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
                var sum = 0.0;
                for (var i = 0; i < 8; i++) { sum += f(at.x); }
                if at.y > 1.0 { sum = f(sum); } else { sum = -sum; }
                return vec4f(sum);
            }";
        // i < 8, i++, sum +=, two square roots, the comparison, the
        // negation.
        let counted = cost(source).unwrap();
        assert_eq!(counted.texture_reads, 0);
        assert_eq!(counted.operations, 7, "{counted:?}");
        // Outside the loop: the branch, its square root and the negation.
        assert_eq!(counted.unlooped, 3, "{counted:?}");
    }

    #[test]
    fn every_loop_counts_its_trips() {
        // A loop in a function called twice, a `for` with a loop inside
        // it, and a `while`.
        let source = "
            var<private> count_work: f32;
            fn f(x: f32) -> f32 {
                var y = x;
                loop { y = y * 0.5; if y < 1.0 { break; } }
                return y;
            }
            @fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
                var sum = 0.0;
                for (var i = 0; i < 8; i++) {
                    sum += f(at.x) + sqrt(sum);
                    var j = 0u;
                    while j < 3u { j += 1u; }
                }
                return vec4f(sum, f(at.y), 0.0, count_work);
            }";
        let counted = instrument(source).unwrap();
        assert_eq!(counted.lines().count(), source.lines().count());
        assert!(naga::front::wgsl::parse_str(&counted).is_ok(), "{counted}");
        // `loop`: the product and the comparison. `for`: i < 8, i++, the
        // sum, the addition and the square root (and the call's
        // `var y = x`, which is no operation). `while`: j < 3 and j += 1.
        for trip in ["loop { count_work += 2.0;", "{ count_work += 5.0;", "while j < 3u { count_work += 2.0;"] {
            assert!(counted.contains(trip), "{trip} in {counted}");
        }
        assert_eq!(counted.matches("count_work +=").count(), 3);
    }

    #[test]
    fn shaking_keeps_what_the_entry_points_reach() {
        let source = "\
// A comment.
struct Unused { a: f32 }
struct Light { colour: vec3f, }
@group(0) @binding(0) var<uniform> light: Light;
@group(0) @binding(1) var<storage, read> spare: array<f32>;
const SCALE = 2.0; /* a /* nested */ comment */
const OTHER: f32 = 1e-3;
alias Colour = vec3f;
fn helper(x: f32) -> f32 { return x * SCALE; }
fn unused() -> f32 { return OTHER; }
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f { return vec4f(f32(i)); }
@fragment fn fs() -> @location(0) vec4f {
    let c: Colour = light.colour; // the light
    return vec4f(c * helper(1.0), 1.0);
}
";
        let shaken = shake(source, &["vs", "fs"]);
        assert_eq!(shaken.lines().count(), source.lines().count());
        for kept in ["struct Light", "var<uniform> light", "const SCALE = 2.0;", "alias Colour", "fn helper", "fn vs", "fn fs"] {
            assert!(shaken.contains(kept), "{kept} in {shaken}");
        }
        for gone in ["Unused", "spare", "OTHER", "fn unused", "comment", "the light"] {
            assert!(!shaken.contains(gone), "{gone} in {shaken}");
        }
        assert!(naga::front::wgsl::parse_str(&shaken).is_ok(), "{shaken}");
        // An entry point alone keeps only what it reaches.
        assert!(!shake(source, &["vs"]).contains("helper"));
    }

    const SOURCE: &str = "a\n#if X\nb\n  #if Y\nc\n  #endif\n#else\nd\n#endif\ne\n";

    #[test]
    fn keeps_the_blocks_of_defined_names_and_the_line_numbers() {
        assert_eq!(preprocess(SOURCE, &[]).unwrap(), "a\n\n\n\n\n\n\nd\n\ne\n");
        assert_eq!(preprocess(SOURCE, &["X"]).unwrap(), "a\n\nb\n\n\n\n\n\n\ne\n");
        assert_eq!(preprocess(SOURCE, &["X", "Y"]).unwrap(), "a\n\nb\n\nc\n\n\n\n\ne\n");
        // A name defined inside a block that is not kept changes nothing.
        assert_eq!(preprocess(SOURCE, &["Y"]).unwrap(), preprocess(SOURCE, &[]).unwrap());
    }

    #[test]
    fn rejects_what_it_does_not_understand() {
        for bad in ["#if X\n", "#endif\n", "#else\n", "#if X\n#else\n#else\n#endif\n", "#if\n#endif\n", "#define X\n"] {
            assert!(preprocess(bad, &[]).is_err(), "{bad:?}");
        }
    }
}
