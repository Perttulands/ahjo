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
#[macro_export]
macro_rules! typed_commands {
    ($($input:ty => $name:literal, $output:ty $(, timeout $timeout:expr)?;)*) => {$(
        impl $crate::TypedCommand for $input {
            const NAME: &'static str = $name;
            $(const TIMEOUT: Option<::std::time::Duration> = Some($timeout);)?
            type Output = $output;
        }
    )*};
}
