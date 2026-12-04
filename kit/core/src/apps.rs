//! The files an Ahjo install holds, as `cargo build` names them: the three
//! apps and `ahjo` itself. The node hands out these and an app's Update
//! takes no other (ARCHITECTURE.md, Install and upgrade).

pub const WINDOWS: &[&str] = &[
    "ahjo-swarm.exe",
    "ahjo-brain.exe",
    "ahjo-desk.exe",
    "ahjo.exe",
];

pub const LINUX: &[&str] = &["ahjo-swarm", "ahjo-brain", "ahjo-desk", "ahjo"];
