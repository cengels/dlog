//! The interface for programs that load dlog as a native library. Requests and responses
//! are JSON; the README describes them.

use std::{ffi::{CStr, CString}, os::raw::c_char, panic::{AssertUnwindSafe, catch_unwind}, path::PathBuf};

use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{entries::Entry, errors::Error, operations::{self, FillRequest}, store::Store};

struct Request {
    /// The absolute path of the data folder.
    folder: PathBuf,
    command: Command
}

/// The fields of a request without the folder.
#[derive(Deserialize)]
#[serde(tag = "command", rename_all = "lowercase", deny_unknown_fields)]
enum Command {
    // With braces, because serde would accept unknown fields otherwise.
    Read {},
    Start {},
    Fill {
        activity: String,
        project: String,
        tags: Vec<String>,
        comment: String,
        from: Option<i64>,
        to: Option<i64>
    },
    Edit {
        index: usize,
        /// The entry as the caller last saw it.
        expected: JsonEntry,
        entry: JsonEntry
    },
    Remove {
        index: usize,
        expected: JsonEntry
    }
}

/// An entry with its times in UNIX seconds.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct JsonEntry {
    from: i64,
    /// Null while the entry is incomplete. With a function of its own, or it could be missing.
    #[serde(deserialize_with = "Option::deserialize")]
    to: Option<i64>,
    activity: String,
    project: String,
    tags: Vec<String>,
    comment: String
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Response {
    Entries(Vec<JsonEntry>),
    Error(Failure)
}

#[derive(Serialize)]
struct Failure {
    kind: &'static str,
    message: String
}

impl Request {
    /// Parses a request. serde can't refuse unknown fields if it also has to
    /// combine the folder with the fields of the command, so the folder is taken out first.
    fn parse(json: &str) -> Result<Self, Failure> {
        let mut fields: Map<String, Value> = serde_json::from_str(json).map_err(Failure::internal)?;
        let folder = fields.remove("folder").ok_or_else(|| Failure::internal("missing field `folder`"))?;

        Ok(Self {
            folder: serde_json::from_value(folder).map_err(Failure::internal)?,
            command: serde_json::from_value(Value::Object(fields)).map_err(Failure::internal)?
        })
    }
}

impl Failure {
    fn internal(message: impl ToString) -> Self {
        Self { kind: "internal", message: message.to_string() }
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        let kind = match error {
            Error::Unreadable(_) | Error::Broken(_) => "unreadable",
            Error::Changed => "changed",
            Error::Invalid(_) => "invalid",
            Error::Incomplete | Error::IncompleteStart(_) => "incomplete",
            Error::NoEntry => "noEntry",
            Error::Io(_) => "io"
        };

        Self { kind, message: error.to_string() }
    }
}

impl From<&Entry> for JsonEntry {
    fn from(entry: &Entry) -> Self {
        Self {
            from: entry.from.timestamp(),
            to: if entry.is_incomplete() { None } else { Some(entry.to.timestamp()) },
            activity: entry.activity.clone(),
            project: entry.project.clone(),
            tags: entry.tags.clone(),
            comment: entry.comment.clone()
        }
    }
}

impl JsonEntry {
    fn into_entry(self) -> Result<Entry, Error> {
        Ok(Entry {
            from: to_time(self.from)?,
            to: self.to.map_or_else(|| Ok(DateTime::UNIX_EPOCH), to_end)?,
            activity: self.activity,
            project: self.project,
            tags: self.tags,
            comment: self.comment
        })
    }
}

fn to_time(seconds: i64) -> Result<DateTime<Utc>, Error> {
    Utc.timestamp_opt(seconds, 0).single().ok_or_else(|| Error::Invalid(format!("The time {} is out of range.", seconds)))
}

/// Converts the end of an entry. It can't be 0, because that means that there is no end.
fn to_end(seconds: i64) -> Result<DateTime<Utc>, Error> {
    if seconds == 0 { Err(Error::Invalid(String::from("The end must not be before the start."))) } else { to_time(seconds) }
}

/// Runs a command, given as a JSON object in UTF-8, and returns the response, a JSON object
/// in UTF-8 as well. Every failure is returned as a response, too.
///
/// # Safety
///
/// `request` must be null or point to a string that ends with a NUL character. The response
/// must be freed with `dlog_free`, and only once.
#[no_mangle]
pub unsafe extern "C" fn dlog_call(request: *const c_char) -> *mut c_char {
    let request = if request.is_null() { None } else { Some(CStr::from_ptr(request)) };

    respond(|| {
        let request = request.ok_or_else(|| Failure::internal("The request is null."))?;
        let request = request.to_str().map_err(Failure::internal)?;

        run(Request::parse(request)?)
    }).into_raw()
}

/// Frees a response of `dlog_call`. Does nothing if it is null.
///
/// # Safety
///
/// `response` must be null or come from `dlog_call`, and must not be used afterwards.
#[no_mangle]
pub unsafe extern "C" fn dlog_free(response: *mut c_char) {
    if !response.is_null() {
        drop(CString::from_raw(response));
    }
}

/// Creates the response from the result of the function. A panic is a failure as well:
/// it must not reach the program that loaded the library.
fn respond(run: impl FnOnce() -> Result<Vec<Entry>, Failure>) -> CString {
    let result = catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| Err(Failure::internal("An unknown error has occurred.")));
    let response = match result {
        Ok(entries) => Response::Entries(entries.iter().map(JsonEntry::from).collect()),
        Err(failure) => Response::Error(failure)
    };

    // Neither can fail: all keys are strings, and JSON escapes NUL characters.
    CString::new(serde_json::to_string(&response).unwrap_or_default()).unwrap_or_default()
}

/// Runs the command and returns all entries after it.
fn run(request: Request) -> Result<Vec<Entry>, Failure> {
    if !request.folder.is_absolute() {
        return Err(Failure::internal("The folder must be an absolute path."));
    }

    let store = Store::new(request.folder);

    let entries = match request.command {
        Command::Read {} => store.read(),
        Command::Start {} => store.change(|entries| operations::start(entries, Utc::now()).map(|_| ())),
        Command::Fill { activity, project, tags, comment, from, to } => {
            let request = FillRequest {
                from: from.map(to_time).transpose()?,
                to: to.map(to_end).transpose()?,
                activity,
                project,
                tags,
                // Like the other values, an empty comment keeps the one of an incomplete entry.
                comment: Some(comment).filter(|comment| !comment.is_empty()),
                is_update: false,
                is_new: false
            };

            store.change(|entries| operations::fill(entries, &request).map(|_| ()))
        },
        Command::Edit { index, expected, entry } => {
            let (expected, entry) = (expected.into_entry()?, entry.into_entry()?);

            store.change(|entries| {
                operations::check_expected(entries, index, &expected)?;
                operations::edit(entries, index, entry)
            })
        },
        Command::Remove { index, expected } => {
            let expected = expected.into_entry()?;

            store.change(|entries| {
                operations::check_expected(entries, index, &expected)?;
                operations::remove(entries, index).map(|_| ())
            })
        }
    };

    Ok(entries?)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_panic_is_an_internal_error() {
        let response = respond(|| panic!("This message in the test output is expected."));

        assert_eq!(response.to_str().unwrap(), r#"{"error":{"kind":"internal","message":"An unknown error has occurred."}}"#);
    }
}
