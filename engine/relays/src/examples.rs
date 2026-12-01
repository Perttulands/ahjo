//! Checks the [`ahjo_relay_model::EXAMPLES`] a new relay starts from.
use crate::Error;
use ahjo_relay_model::{EXAMPLES, Example};

pub(crate) fn find(name: &str) -> Result<&'static Example, Error> {
    ahjo_relay_model::example(name).ok_or_else(|| {
        let names: Vec<_> = EXAMPLES.iter().map(|e| e.name).collect();
        Error::new(
            "not_found",
            format!("no example {name:?}; the examples are {}", names.join(", ")),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Harnesses, SavedAgentStore, validate};
    use ahjo_relay_model::Relay;

    #[test]
    fn every_example_is_a_valid_relay() {
        for example in EXAMPLES {
            let relay = Relay::parse(example.definition)
                .unwrap_or_else(|e| panic!("{}: {e:?}", example.name));
            assert_eq!(relay.slug, example.name);
            assert_eq!(relay.title, example.title);
            let agents =
                SavedAgentStore::new(ahjo_testkit::fresh_dir("example-agents").join("agents"));
            let report = validate(&relay, &agents, &Harnesses::default());
            assert!(
                report.errors.is_empty(),
                "{}: {:?}",
                example.name,
                report.errors
            );
            assert!(
                report.warnings.is_empty(),
                "{}: {:?}",
                example.name,
                report.warnings
            );
        }
    }
}
