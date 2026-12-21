"""The server, built with the site it serves (src/main.rs)."""

load("@rules_rust//rust:defs.bzl", "rust_binary")

DEPS = [
    "//record",
    "//site",
    "//telemetry",
    "//terrain:format",
    "@crates//:axum",
    "@crates//:clap",
    "@crates//:serde_json",
    "@crates//:sha2",
    "@crates//:tar",
    "@crates//:tokio",
    "@crates//:tower-http",
]

def server(name, data, tars = True, page = None, **kwargs):
    """The server with `data` as its site, the terrain's tars' index
    compiled in (TARS_INDEX in src/main.rs) unless `tars` is False.
    `page` is the directory of the page served at / and of its build's
    id, if it is not the site's own (PAGE in src/main.rs)."""
    rust_binary(
        name = name,
        srcs = ["//server:src/main.rs"],
        crate_root = "//server:src/main.rs",
        compile_data = ["//web:terrain_tars_index"] if tars else [],
        data = data + (["//web:terrain_tars_index"] if tars else []),
        edition = "2024",
        rustc_env = ({"SITE_TARS_INDEX": "$(rootpath //web:terrain_tars_index)"} if tars else {}) |
                    ({"SITE_PAGE": page} if page else {}),
        deps = DEPS,
        **kwargs
    )
