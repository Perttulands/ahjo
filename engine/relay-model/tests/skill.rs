//! The ahjo skill's facts about relay files stay true: it states no schema
//! number, which went stale twice (it said 5 at 6, then 7 at 9), and it names
//! every harness id and gate port an agent writes.

use ahjo_relay_model::{GATE_FAIL, GATE_IN, GATE_JUDGE, GATE_PASS, Harness};

fn skill() -> Vec<(String, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/ahjo");
    let mut files = vec![root.join("SKILL.md")];
    for file in std::fs::read_dir(root.join("references")).unwrap() {
        files.push(file.unwrap().path());
    }
    files
        .into_iter()
        .map(|f| {
            let text = std::fs::read_to_string(&f).unwrap();
            (f.file_name().unwrap().to_string_lossy().into_owned(), text)
        })
        .collect()
}

#[test]
fn the_skill_states_no_schema_number() {
    for (name, text) in skill() {
        let words: Vec<&str> = text.split_whitespace().collect();
        for pair in words.windows(2) {
            let number = pair[1].trim_matches(|c: char| !c.is_ascii_alphanumeric());
            assert!(
                !(pair[0].to_lowercase().ends_with("schema") && number.parse::<u32>().is_ok()),
                "{name} says `{} {}`: say where the current schema comes from instead",
                pair[0],
                pair[1]
            );
        }
    }
}

#[test]
fn the_relays_reference_names_every_harness_and_gate_port() {
    let (_, text) = skill()
        .into_iter()
        .find(|(name, _)| name == "relays.md")
        .unwrap();
    for harness in Harness::ALL.iter().filter(|h| !h.is_unset()) {
        assert!(
            text.contains(&format!("`{}`", harness.as_str())),
            "relays.md does not name the harness `{harness}`"
        );
    }
    for port in [GATE_IN, GATE_PASS, GATE_FAIL, GATE_JUDGE] {
        assert!(
            text.contains(&format!("<gate-id>:{port}`")),
            "relays.md does not name the gate port `{port}`"
        );
    }
}
