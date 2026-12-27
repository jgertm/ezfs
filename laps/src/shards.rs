//! The shards of a Bazel test. Each runs on a machine of its own.

/// Which of `count` items this shard of a Bazel test takes (`shard_count`);
/// all of them in a test without shards.
pub fn mine(count: usize) -> impl Iterator<Item = usize> + Clone {
    let number = |name| std::env::var(name).ok().and_then(|v| v.parse::<usize>().ok());
    let (index, of) = (number("TEST_SHARD_INDEX").unwrap_or(0), number("TEST_TOTAL_SHARDS").unwrap_or(1));
    if let Ok(status) = std::env::var("TEST_SHARD_STATUS_FILE") {
        std::fs::write(status, "").expect("the status file");
    }
    (0..count).filter(move |n| n % of == index)
}
