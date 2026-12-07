//! Each command as data: the `Request` the command line parses into, and the
//! `Answer` `docfit_service::handle` gives it, each read and written as JSON
//! (`agent-cli help handle`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// A command, as the command line gives it: `{"command": "check", "repo": null}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Request {
    Check {
        repo: Option<PathBuf>,
    },
    Init {
        repo: Option<PathBuf>,
        dry_run: bool,
    },
    Ratchet {
        repo: Option<PathBuf>,
        local_refs: bool,
        dry_run: bool,
    },
    Next {
        repo: Option<PathBuf>,
        all: bool,
        /// The tool and version that lists the tasks, `docfit <version>`.
        by: String,
        /// The steps of each topic of the manual: what `docfit help <topic>`
        /// prints, without its title.
        steps: BTreeMap<String, String>,
    },
    Where {
        file: PathBuf,
    },
}

/// What a command prints, and the code it exits with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub text: String,
    pub code: u8,
}

#[cfg(test)]
mod tests {
    use super::{Answer, Request};
    use std::path::PathBuf;

    #[test]
    fn a_request_is_tagged_by_its_command() {
        let request = Request::Ratchet {
            repo: Some(PathBuf::from("r")),
            local_refs: true,
            dry_run: false,
        };
        let text = serde_json::to_string(&request).expect("serializes");
        assert_eq!(
            text,
            r#"{"command":"ratchet","repo":"r","local_refs":true,"dry_run":false}"#
        );
        assert_eq!(
            serde_json::from_str::<Request>(&text).expect("reads back"),
            request
        );
    }

    #[test]
    fn an_answer_reads_back_as_written() {
        let answer = Answer {
            text: "{}".to_string(),
            code: 1,
        };
        let text = serde_json::to_string(&answer).expect("serializes");
        assert_eq!(
            serde_json::from_str::<Answer>(&text).expect("reads back"),
            answer
        );
    }
}
