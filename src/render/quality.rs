//! Runtime knobs read from the environment (useful on weak / software GPUs).
//!   INKLING_SHADOWS=0  INKLING_SSAO=0  INKLING_PROXIES=0  INKLING_TREES=0
//!   INKLING_SHADOW_MAP=<size>  INKLING_SSAO_QUALITY=0..3
//!   INKLING_MID_TREE_SHADOWS=1  (default: 0)

pub fn flag(name: &str) -> bool {
    std::env::var(name).map(|v| v != "0").unwrap_or(true)
}

pub fn flag_with_default(name: &str, default: bool) -> bool {
    std::env::var(name).map(|v| v != "0").unwrap_or(default)
}

pub fn value(name: &str, default: u32) -> u32 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
