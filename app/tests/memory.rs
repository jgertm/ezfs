//! What the renderer holds on the GPU (`render::account`, README
//! "Memory"): a phone's canvas under a phone's budget starts within it
//! and draws, and the targets the renderer made are, to the byte, what
//! the accounting says it makes.

use crate::page;

use std::io;

use serde_json::Value;

/// The iPhone's canvas (390 by 699 CSS pixels at three device pixels to
/// one) and a phone's budget, MiB (`render::memory::Class::budget`).
const PHONE: &str = "pixels=1170x2097&budget=256";

fn json(chrome: &mut browser::Chrome, name: &str) -> io::Result<Value> {
    let text = chrome.evaluate(&format!("document.body.dataset.{name} ?? 'null'"))?;
    Ok(serde_json::from_str(text.as_str().unwrap_or("null")).unwrap_or(Value::Null))
}

#[test]
fn a_phone_s_canvas_starts_within_its_budget_and_draws() -> io::Result<()> {
    let (_server, mut chrome) = page::open(&format!("still&{PHONE}&{}", page::DAY))?;
    let chrome = &mut chrome;
    let memory = json(chrome, "memory")?;
    println!("memory: {memory}");
    let budget = memory["budget"].as_u64().expect("a budget");
    assert_eq!(budget, 256 << 20);
    let accounted = memory["accounted"].as_u64().expect("accounted");
    assert!(accounted <= budget, "{accounted} over {budget}: {memory}");
    // Smaller than the canvas, which at the hybrid's samples would be
    // twice the budget.
    assert!(memory["most"].as_f64().is_some_and(|most| most < 1.0), "{memory}");
    let picture = chrome.evaluate("document.body.dataset.picture")?;
    println!("picture: {picture}");
    // What the renderer made is what was accounted.
    let targets = json(chrome, "targets")?;
    println!("targets: {targets}");
    assert_eq!(targets["made"], targets["accounted"], "{targets}");
    assert!(targets["all"].as_u64().is_some_and(|all| all <= budget), "{targets}");
    // And it drew: the picture is not black.
    let brightness = page::brightness(chrome)?;
    assert!(brightness > 10.0, "{brightness}");
    Ok(())
}
