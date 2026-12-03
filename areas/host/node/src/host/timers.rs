//! Timers: the host's own systemd timers, the user's and the system's,
//! with their activations in a window. Past ones are read from the
//! journal, where the service's manager recorded them; coming ones are
//! systemd's next elapse and, for a calendar, `systemd-analyze calendar`'s
//! times after it. Nothing is guessed: a past activation the journal does
//! not hold is said to be unread, never shown as none.
//!
//! A timer is the host's own when its unit file is under
//! `~/.config/systemd/user` or `/etc`; the distribution's, under
//! `/usr/lib`, are left out. Read only when asked.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ahjo_host_contract::{HostTimer, HostTimerActivation, HostTimerResult, HostTimerScope};

use super::services::systemd::{self, Manager};

/// The most activations a timer lists on each side of now.
pub const MOST: usize = 200;
/// The most one systemd call may take.
const READ: Duration = Duration::from_secs(10);
/// What `timer_list` reads when the caller does not say: a day back and a
/// week ahead.
pub const BACK: u64 = 24 * 3600 * 1000;
pub const AHEAD: u64 = 7 * BACK;

/// The journal's message ids for a unit's life (systemd's catalog).
mod message {
    /// `Starting …`: a start job began.
    pub const STARTING: &str = "7d4958e842da4a758f6c1cdc7b36dcc5";
    /// A job ended well: `Finished …`, `Started …`, `Stopped …`.
    pub const JOB_DONE: &str = "39f53479d3a045ac8e11786248231fbf";
    /// `Failed to start …`: a job ended badly.
    pub const JOB_FAILED: &str = "be02cf6855d2428ba40df7e9d022f03d";
    /// `Main process exited, code=…, status=…`.
    pub const EXITED: &str = "98e322203f7a4ed290d09fe03c09fe15";
    /// `Failed with result '…'`: the unit failed.
    pub const FAILED: &str = "d9b373ed55a64feb8242e02dbe79a49c";
    /// `Deactivated successfully`.
    pub const DEACTIVATED: &str = "7ad2d189f7e94e70a38c781354912448";
    /// `Consumed … CPU time`: logged as the unit goes inactive.
    pub const CONSUMED: &str = "ae8f7b866b0347b9af31fe1c80b127c0";
    pub const ALL: [&str; 7] = [
        STARTING,
        JOB_DONE,
        JOB_FAILED,
        EXITED,
        FAILED,
        DEACTIVATED,
        CONSUMED,
    ];
}

/// The host's own timers with their activations whose start is in
/// [`from`, `until`) (Unix ms), and what could not be read.
pub async fn list(from: u64, until: u64) -> (Vec<HostTimer>, Vec<String>) {
    let config = user_config();
    let (user, system) = tokio::join!(
        scope(HostTimerScope::User, &config, from, until),
        scope(HostTimerScope::System, &config, from, until),
    );
    let mut timers = Vec::new();
    let mut errors = Vec::new();
    for (name, read) in [("user", user), ("system", system)] {
        match read {
            Ok((found, unread)) => {
                timers.extend(found);
                errors.extend(unread);
            }
            Err(error) => errors.push(format!("the {name} timers could not be read: {error}")),
        }
    }
    timers.sort_by(|a, b| a.unit.cmp(&b.unit));
    (timers, errors)
}

/// `~/.config/systemd/user`, where the user's own units are. The home's,
/// not `XDG_CONFIG_HOME`'s: a node may keep its own config elsewhere,
/// while the user's manager reads its units from the home.
fn user_config() -> PathBuf {
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(".config/systemd/user"))
        .unwrap_or_default()
}

/// Whether a unit file is the host's own rather than the distribution's.
fn owned(fragment: &str, config: &Path) -> bool {
    fragment.starts_with("/etc/")
        || (!config.as_os_str().is_empty() && Path::new(fragment).starts_with(config))
}

fn manager(scope: HostTimerScope) -> Manager<'static> {
    match scope {
        HostTimerScope::User => Manager::Own,
        HostTimerScope::System => Manager::System,
    }
}

async fn run(
    scope: HostTimerScope,
    program: &str,
    args: &[&str],
) -> Result<(String, String), String> {
    let c = systemd::call(manager(scope), program, args)?;
    systemd::read(c, program, READ).await
}

/// One manager's own timers.
async fn scope(
    scope: HostTimerScope,
    config: &Path,
    from: u64,
    until: u64,
) -> Result<(Vec<HostTimer>, Vec<String>), String> {
    let (listed, _) = run(
        scope,
        "systemctl",
        &["list-timers", "--all", "-o", "json", "--no-pager"],
    )
    .await?;
    let listed = listed_timers(&listed)?;
    if listed.is_empty() {
        return Ok(Default::default());
    }
    // The timers, and their services for their type.
    let mut args = vec![
        "show",
        "--no-pager",
        "--property=Id,Description,FragmentPath,TimersCalendar,TimersMonotonic,Type,ExecStart",
    ];
    args.extend(
        listed
            .iter()
            .flat_map(|t| [t.unit.as_str(), t.service.as_str()])
            .filter(|unit| !unit.is_empty()),
    );
    let (shown, _) = run(scope, "systemctl", &args).await?;
    let shown = shown_units(&shown);
    let oneshot: Vec<&str> = shown
        .iter()
        .filter(|s| s.kind == "oneshot")
        .map(|s| s.id.as_str())
        .collect();
    let mut timers: Vec<(Listed, Shown)> = listed
        .into_iter()
        .filter_map(|t| {
            let unit = shown.iter().find(|s| s.id == t.unit)?.clone();
            owned(&unit.fragment, config).then_some((t, unit))
        })
        .collect();
    timers.sort_by(|a, b| a.0.unit.cmp(&b.0.unit));
    if timers.is_empty() {
        return Ok(Default::default());
    }
    let services: Vec<&str> = timers.iter().map(|(t, _)| t.service.as_str()).collect();
    let journal = journal(scope, &services, &oneshot, from).await;
    let comings = timers
        .iter()
        .map(|(t, s)| coming(t.next, &s.calendars, from, until));
    let comings = futures_util::future::join_all(comings).await;
    let unread = timers
        .iter()
        .zip(&comings)
        .filter_map(|((t, _), c)| Some(format!("{}: {}", t.unit, c.error.as_ref()?)))
        .collect();
    let timers = timers
        .into_iter()
        .zip(comings)
        .map(|((t, s), coming)| {
            let (past, journal_error) = match &journal {
                Err(error) => (
                    Vec::new(),
                    Some(format!("the journal could not be read: {error}")),
                ),
                Ok(read) => {
                    let past: Vec<HostTimerActivation> = read
                        .get(&t.service)
                        .into_iter()
                        .flatten()
                        .filter(|a| a.start >= from && a.start < until)
                        .cloned()
                        .collect();
                    // systemd says it started the service in the window,
                    // yet the journal holds no activation: it is not read.
                    let missing = t
                        .last
                        .filter(|l| past.is_empty() && *l >= from && *l < until);
                    let error = missing.map(|_| {
                        format!(
                            "the journal holds no activation of {} though systemd last started it \
                             in this window; this node's user may not read that journal",
                            t.service
                        )
                    });
                    (past, error)
                }
            };
            let (activations, capped_past) = capped(past, coming.activations);
            let commands = shown
                .iter()
                .find(|u| u.id == t.service)
                .map(|u| u.commands.clone())
                .unwrap_or_default();
            HostTimer {
                unit: t.unit,
                scope,
                service: t.service,
                description: s.description,
                commands,
                triggers: s.triggers,
                next: t.next,
                last: t.last,
                activations,
                capped: capped_past || coming.capped,
                capped_past,
                capped_coming: coming.capped,
                journal_error,
            }
        })
        .collect();
    Ok((timers, unread))
}

/// One timer as `systemctl list-timers -o json` gives it.
struct Listed {
    unit: String,
    service: String,
    next: Option<u64>,
    last: Option<u64>,
}

fn listed_timers(json: &str) -> Result<Vec<Listed>, String> {
    let rows: Vec<serde_json::Value> = serde_json::from_str(json.trim())
        .map_err(|e| format!("systemctl list-timers gave no list: {e}"))?;
    // systemd's times are µs, and 0 (or none) where there is none.
    let at = |v: &serde_json::Value| v.as_u64().filter(|us| *us > 0).map(|us| us / 1000);
    Ok(rows
        .iter()
        .filter_map(|row| {
            Some(Listed {
                unit: row["unit"].as_str()?.to_owned(),
                service: row["activates"].as_str().unwrap_or_default().to_owned(),
                next: at(&row["next"]),
                last: at(&row["last"]),
            })
        })
        .collect())
}

/// One timer or service as `systemctl show` gives it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Shown {
    id: String,
    description: String,
    fragment: String,
    /// Its triggers, as its unit file says them.
    triggers: Vec<String>,
    /// Its `OnCalendar` specs.
    calendars: Vec<String>,
    /// A service's type: `oneshot`, `simple`, `notify`.
    kind: String,
    /// A service's `ExecStart` command lines.
    commands: Vec<String>,
}

/// `systemctl show`'s answer for several units: a block of `Name=value`
/// lines each, a blank line between. A timer's triggers come as
/// `TimersCalendar={ OnCalendar=… ; next_elapse=… }`, one line each, and
/// monotonic ones in µs words (`OnBootUSec=5min`), which the unit file
/// writes as `OnBootSec=5min`.
fn shown_units(show: &str) -> Vec<Shown> {
    let mut units = Vec::new();
    let mut unit = Shown::default();
    for line in show.lines().chain([""]) {
        let Some((name, value)) = line.split_once('=') else {
            if !unit.id.is_empty() {
                units.push(std::mem::take(&mut unit));
            }
            continue;
        };
        match name {
            "Id" => unit.id = value.to_owned(),
            "Description" => unit.description = value.to_owned(),
            "FragmentPath" => unit.fragment = value.to_owned(),
            "Type" => unit.kind = value.to_owned(),
            // `{ path=/bin/x ; argv[]=/bin/x --y ; ignore_errors=no ; … }`
            "ExecStart" => {
                if let Some(argv) = value
                    .split(" ; ")
                    .find_map(|part| part.trim_start_matches('{').trim().strip_prefix("argv[]="))
                {
                    unit.commands.push(argv.trim().to_owned());
                }
            }
            "TimersCalendar" | "TimersMonotonic" => {
                let inner = value.trim_start_matches('{').trim_end_matches('}').trim();
                let trigger = inner.split(" ; ").next().unwrap_or_default().trim();
                let Some((kind, spec)) = trigger.split_once('=') else {
                    continue;
                };
                let kind = kind
                    .strip_suffix("USec")
                    .map_or(kind.to_owned(), |k| format!("{k}Sec"));
                if kind == "OnCalendar" {
                    unit.calendars.push(spec.to_owned());
                }
                unit.triggers.push(format!("{kind}={spec}"));
            }
            _ => {}
        }
    }
    units
}

/// A timer's coming activations in the window, and why its calendar's
/// could not be read (the answer's errors say so).
struct Coming {
    activations: Vec<HostTimerActivation>,
    capped: bool,
    error: Option<String>,
}

/// systemd's next, then each calendar spec's times after it: a timer
/// systemd holds no next for is not coming at all.
async fn coming(next: Option<u64>, calendars: &[String], from: u64, until: u64) -> Coming {
    let mut coming = Coming {
        activations: Vec::new(),
        capped: false,
        error: None,
    };
    let Some(next) = next else {
        return coming;
    };
    let mut times = vec![next];
    // Times after this one: systemd's next, or the window's start.
    let base = (next.max(from.saturating_sub(1000)) / 1000).to_string();
    let base = format!("--base-time=@{base}");
    let iterations = format!("--iterations={}", MOST + 1);
    for spec in calendars {
        let args = [
            "calendar",
            base.as_str(),
            iterations.as_str(),
            spec.as_str(),
        ];
        let c = systemd::call(Manager::System, "systemd-analyze", &args);
        let read = match c {
            Ok(c) => systemd::read(c, "systemd-analyze", READ).await,
            Err(error) => Err(error),
        };
        match read {
            Ok((out, _)) => times.extend(calendar_times(&out).into_iter().filter(|t| *t > next)),
            Err(error) => {
                coming.error = Some(format!("the calendar {spec} could not be read: {error}"))
            }
        }
    }
    times.sort_unstable();
    times.dedup();
    let mut times: Vec<u64> = times
        .into_iter()
        .filter(|t| *t >= from && *t < until)
        .collect();
    if times.len() > MOST {
        times.truncate(MOST);
        coming.capped = true;
    }
    coming.activations = times
        .into_iter()
        .map(|start| HostTimerActivation {
            start,
            end: None,
            result: HostTimerResult::Coming,
            exit_status: None,
            failure: None,
        })
        .collect();
    coming
}

/// The past activations kept newest, the coming ones (already capped)
/// after them, and whether the past ones were cut.
fn capped(
    mut past: Vec<HostTimerActivation>,
    coming: Vec<HostTimerActivation>,
) -> (Vec<HostTimerActivation>, bool) {
    past.sort_by_key(|a| a.start);
    let cut = past.len() > MOST;
    if cut {
        past.drain(..past.len() - MOST);
    }
    past.extend(coming);
    (past, cut)
}

/// `systemd-analyze calendar`'s times, Unix ms. Each iteration says its
/// time in UTC once: on its own line when the host's zone is UTC, on the
/// `(in UTC)` line after it when not.
fn calendar_times(out: &str) -> Vec<u64> {
    out.lines()
        .filter_map(|line| {
            let (label, value) = line.split_once(": ")?;
            let label = label.trim();
            let named =
                label == "Next elapse" || label == "(in UTC)" || label.starts_with("Iteration #");
            let value = value.trim().strip_suffix(" UTC").filter(|_| named)?;
            // `Thu 2026-12-03 01:30:00`
            let mut words = value.split_whitespace().skip(1);
            utc_ms(words.next()?, words.next()?)
        })
        .collect()
}

/// `2026-12-03` and `01:30:00` in UTC as Unix ms.
fn utc_ms(date: &str, time: &str) -> Option<u64> {
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let mut t = time.split(':').map(|p| p.parse::<i64>().ok());
    let (h, min, s) = (t.next()??, t.next()??, t.next()??);
    // Days from 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from((days * 86_400 + h * 3600 + min * 60 + s) * 1000).ok()
}

/// What the journal says the services' activations since `from` were,
/// by service. An activation that began before `from` is left out, as
/// its start is not read. `oneshot` names the services whose start job
/// ends with the service.
async fn journal(
    scope: HostTimerScope,
    services: &[&str],
    oneshot: &[&str],
    from: u64,
) -> Result<BTreeMap<String, Vec<HostTimerActivation>>, String> {
    // `--system` is said, as without it a user who may not read the
    // system's journal is shown nothing as if there were nothing.
    let (journal, unit_field, invocation_field) = match scope {
        HostTimerScope::User => (None, "USER_UNIT", "USER_INVOCATION_ID"),
        HostTimerScope::System => (Some("--system"), "UNIT", "INVOCATION_ID"),
    };
    let since = format!("--since=@{}", from / 1000);
    let fields = format!(
        "--output-fields=MESSAGE_ID,{unit_field},{invocation_field},JOB_TYPE,JOB_RESULT,\
         UNIT_RESULT,EXIT_CODE,EXIT_STATUS"
    );
    // Same-field matches are either-or, and the fields both: these
    // services' entries with these ids.
    let matches: Vec<String> = services
        .iter()
        .map(|s| format!("{unit_field}={s}"))
        .chain(message::ALL.iter().map(|id| format!("MESSAGE_ID={id}")))
        .collect();
    let mut args: Vec<&str> = journal.into_iter().collect();
    args.extend(["-o", "json", "--no-pager", since.as_str(), fields.as_str()]);
    args.extend(matches.iter().map(String::as_str));
    let (out, _) = run(scope, "journalctl", &args).await?;
    Ok(activations(&out, unit_field, invocation_field, oneshot))
}

/// The journal's entries (`-o json`, oldest first) as activations, by
/// service. One invocation is one activation. It starts at `Starting`, or
/// at its start job's end where systemd logs no `Starting` (a simple
/// service). A oneshot service ends as its start job does (`Finished`);
/// any other only begins then, and ends when the unit goes inactive or
/// fails.
fn activations(
    out: &str,
    unit_field: &str,
    invocation_field: &str,
    oneshot: &[&str],
) -> BTreeMap<String, Vec<HostTimerActivation>> {
    #[derive(Default)]
    struct Seen {
        start: Option<u64>,
        end: Option<u64>,
        failed: bool,
        exit_status: Option<i32>,
        failure: Option<String>,
    }
    let mut seen: BTreeMap<(String, String), Seen> = BTreeMap::new();
    for line in out.lines() {
        let Ok(entry) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let field = |name: &str| entry[name].as_str();
        let (Some(unit), Some(invocation), Some(id)) = (
            field(unit_field),
            field(invocation_field),
            field("MESSAGE_ID"),
        ) else {
            continue;
        };
        let Some(at) = field("__REALTIME_TIMESTAMP").and_then(|t| t.parse::<u64>().ok()) else {
            continue;
        };
        let at = at / 1000;
        let one = seen
            .entry((unit.to_owned(), invocation.to_owned()))
            .or_default();
        let start_job = field("JOB_TYPE") == Some("start");
        match id {
            message::STARTING if start_job => one.start = one.start.or(Some(at)),
            message::JOB_DONE if start_job && !oneshot.contains(&unit) => {
                one.start = one.start.or(Some(at))
            }
            message::JOB_DONE => one.end = one.end.or(Some(at)),
            message::JOB_FAILED => {
                one.failed = true;
                one.end = one.end.or(Some(at));
                if one.failure.is_none() {
                    one.failure = field("JOB_RESULT").map(str::to_owned);
                }
            }
            message::FAILED => {
                one.failed = true;
                one.end = one.end.or(Some(at));
                one.failure = field("UNIT_RESULT")
                    .map(str::to_owned)
                    .or(one.failure.take());
            }
            message::DEACTIVATED | message::CONSUMED => one.end = one.end.or(Some(at)),
            message::EXITED if field("EXIT_CODE") == Some("exited") => {
                let status = field("EXIT_STATUS").and_then(|s| s.parse::<i32>().ok());
                // The first status that is not 0 says most, else the last.
                if one.exit_status.is_none_or(|s| s == 0) {
                    one.exit_status = status;
                }
            }
            _ => {}
        }
    }
    let mut by_service: BTreeMap<String, Vec<HostTimerActivation>> = BTreeMap::new();
    for ((unit, _), one) in seen {
        let Some(start) = one.start else { continue };
        let result = match (one.failed, one.end) {
            (true, _) => HostTimerResult::Failed,
            (false, Some(_)) => HostTimerResult::Done,
            (false, None) => HostTimerResult::Running,
        };
        by_service
            .entry(unit)
            .or_default()
            .push(HostTimerActivation {
                start,
                end: one.end,
                result,
                exit_status: one.exit_status,
                failure: one.failure,
            });
    }
    for list in by_service.values_mut() {
        list.sort_by_key(|a| a.start);
    }
    by_service
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_calendar_times_in_utc_whatever_the_hosts_zone() {
        let helsinki = "  Original form: *-*-* 03:30:00
Normalized form: *-*-* 03:30:00
    Next elapse: Thu 2026-12-03 03:30:00 EET
       (in UTC): Thu 2026-12-03 01:30:00 UTC
       From now: 3h left
   Iteration #2: Fri 2026-12-04 03:30:00 EET
       (in UTC): Fri 2026-12-04 01:30:00 UTC
       From now: 1 day 3h left
";
        let utc = "Normalized form: *-*-* 01:30:00
    Next elapse: Thu 2026-12-03 01:30:00 UTC
       From now: 1h 45min left
   Iteration #2: Fri 2026-12-04 01:30:00 UTC
       From now: 1 day 1h left
";
        let day = 86_400_000;
        let first = 1_796_261_400_000;
        assert_eq!(calendar_times(helsinki), [first, first + day]);
        assert_eq!(calendar_times(utc), [first, first + day]);
        assert_eq!(utc_ms("1970-01-01", "00:00:01"), Some(1000));
        assert_eq!(utc_ms("2000-03-01", "00:00:00"), Some(951_868_800_000));
    }

    #[test]
    fn a_services_command_is_each_exec_start_as_systemd_gives_its_arguments() {
        let show = "Id=backup.service
Type=oneshot
ExecStart={ path=/usr/local/sbin/backup ; argv[]=/usr/local/sbin/backup --all ; ignore_errors=no ; start_time=[n/a] ; stop_time=[n/a] ; pid=0 ; code=(null) ; status=0/0 }
ExecStart={ path=/bin/sync ; argv[]=/bin/sync ; ignore_errors=yes ; start_time=[n/a] ; stop_time=[n/a] ; pid=0 ; code=(null) ; status=0/0 }

Id=quiet.service
ExecStart=
";
        let units = shown_units(show);
        assert_eq!(
            units[0].commands,
            ["/usr/local/sbin/backup --all", "/bin/sync"]
        );
        assert!(
            units[1].commands.is_empty(),
            "no command said, none made up"
        );
    }

    #[test]
    fn a_unit_file_under_etc_or_the_users_config_is_the_hosts_own() {
        let config = Path::new("/home/u/.config/systemd/user");
        assert!(owned("/etc/systemd/system/landmass-backup.timer", config));
        assert!(owned(
            "/home/u/.config/systemd/user/chrote-beads-backup.timer",
            config
        ));
        assert!(!owned(
            "/usr/lib/systemd/user/launchpadlib-cache-clean.timer",
            config
        ));
        assert!(!owned("/usr/lib/systemd/system/apt-daily.timer", config));
        assert!(!owned("/home/u/.config/systemd/user-other/x.timer", config));
        assert!(!owned("", Path::new("")));
    }

    #[test]
    fn a_service_that_is_not_oneshot_begins_at_started_and_ends_when_it_goes_inactive() {
        let entry = |at: u64, id: &str, invocation: &str, job: &str| {
            format!(
                r#"{{"__REALTIME_TIMESTAMP":"{}","MESSAGE_ID":"{id}","UNIT":"web.service","INVOCATION_ID":"{invocation}","JOB_TYPE":"{job}","JOB_RESULT":"done"}}"#,
                at * 1000
            )
        };
        let out = [
            entry(1000, message::JOB_DONE, "a", "start"),
            entry(5000, message::DEACTIVATED, "a", ""),
            entry(9000, message::JOB_DONE, "b", "start"),
        ]
        .join("\n");
        let read = activations(&out, "UNIT", "INVOCATION_ID", &[]);
        let seen: Vec<_> = read["web.service"]
            .iter()
            .map(|a| (a.start, a.end, a.result))
            .collect();
        assert_eq!(
            seen,
            [
                (1000, Some(5000), HostTimerResult::Done),
                (9000, None, HostTimerResult::Running)
            ]
        );
        // The same entries for a oneshot: `Finished` is its end, and one
        // whose `Starting` is not read is left out.
        let read = activations(&out, "UNIT", "INVOCATION_ID", &["web.service"]);
        assert_eq!(read.get("web.service"), None);
    }
}
