//! Time zones by IANA name, on any node.

use jiff::tz::{TimeZone, TimeZoneDatabase};

/// The zone `name` names, from the node's own database first and then the
/// copy built into Ahjo. A node's database can lack names another machine
/// still gives: Ubuntu 24.04 moved the old ones (`Europe/Kiev`, which
/// Windows gives for Helsinki's zone) to `tzdata-legacy`, so a name the
/// app read on Windows was refused on Linux nodes.
pub fn named(name: &str) -> Option<TimeZone> {
    jiff::tz::TimeZone::get(name)
        .or_else(|_| TimeZoneDatabase::bundled().get(name))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_name_the_system_lacks_is_still_known() {
        let kiev = named("Europe/Kiev").expect("Europe/Kiev");
        let kyiv = named("Europe/Kyiv").expect("Europe/Kyiv");
        let at = jiff::Timestamp::from_second(1_780_000_000).unwrap();
        assert_eq!(kiev.to_offset(at), kyiv.to_offset(at));
    }

    #[test]
    fn a_name_no_database_has_is_refused() {
        assert!(named("Europe/Atlantis").is_none());
    }
}
