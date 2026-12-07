"""The server, built with the site it serves (src/main.rs)."""

load("@rules_rust//rust:defs.bzl", "rust_binary")

DEPS = [
    "//site",
    "//telemetry",
    "@crates//:axum",
    "@crates//:clap",
    "@crates//:serde_json",
    "@crates//:tar",
    "@crates//:tokio",
    "@crates//:tower-http",
]

def server(name, data, tars = True, **kwargs):
    """The server with `data` as its site, the terrain's tars' paths
    compiled in (TARS in src/main.rs) unless `tars` is False."""
    rust_binary(
        name = name,
        srcs = ["//server:src/main.rs"],
        crate_root = "//server:src/main.rs",
        compile_data = ["//web:terrain_tars"] if tars else [],
        data = data,
        edition = "2024",
        rustc_env = {"SITE_TARS": "$(rootpaths //web:terrain_tars)"} if tars else {},
        deps = DEPS,
        **kwargs
    )
