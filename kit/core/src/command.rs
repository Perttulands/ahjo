//! The typed command a node defines and an app calls.

use serde::{Serialize, de::DeserializeOwned};
use std::time::Duration;

pub trait TypedCommand: Serialize + DeserializeOwned + 'static {
    /// The same command name used by the CLI and MCP.
    const NAME: &'static str;

    /// A longer wait for commands whose work outlasts an ordinary request.
    const TIMEOUT: Option<Duration> = None;

    type Output: Serialize + DeserializeOwned + Send + 'static;
}

/// Ties each contract request to its command name and output, the one way
/// a contract says so: `Request => "noun_verb", Output;`, with
/// `, timeout <Duration>` before the `;` for a command that waits longer.
/// Begun with `names NAMES;`, it also makes `pub const NAMES`, the names in
/// order, which the area's listing is made of ([`command_names!`]), so a
/// command added here is listed.
#[macro_export]
macro_rules! typed_commands {
    (names $names:ident; $($input:ty => $name:literal, $output:ty $(, timeout $timeout:expr)?;)*) => {
        $crate::typed_commands! { $($input => $name, $output $(, timeout $timeout)?;)* }
        /// These commands' names, as the area lists them.
        pub const $names: &[&str] = &[$(<$input as $crate::TypedCommand>::NAME),*];
    };
    ($($input:ty => $name:literal, $output:ty $(, timeout $timeout:expr)?;)*) => {$(
        impl $crate::TypedCommand for $input {
            const NAME: &'static str = $name;
            $(const TIMEOUT: Option<::std::time::Duration> = Some($timeout);)?
            type Output = $output;
        }
    )*};
}

/// Several `names` lists ([`typed_commands!`]) as one, in a constant: an
/// area whose commands sit in several modules lists them all.
#[macro_export]
macro_rules! command_names {
    ($($part:expr),+ $(,)?) => {{
        const LEN: usize = 0 $(+ $part.len())+;
        const NAMES: [&str; LEN] = {
            let mut names = [""; LEN];
            let mut at = 0;
            $(
                let part: &[&str] = $part;
                let mut i = 0;
                while i < part.len() {
                    names[at] = part[i];
                    at += 1;
                    i += 1;
                }
            )+
            names
        };
        &NAMES
    }};
}
