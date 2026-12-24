//! Calls the exported functions the way another program does.

use std::{ffi::{CStr, CString}, fs, os::raw::c_char, ptr};

use chrono::Utc;
use dlog::ffi::{dlog_call, dlog_free};
use serde_json::{Value, json};
use tempfile::TempDir;

/// 20 December 2025 at 23:00:00 UTC
const TIME: i64 = 1_766_271_600;

/// Sends the bytes, which must end with a NUL character, and returns the response.
fn call_raw(request: *const c_char) -> Value {
    unsafe {
        let response = dlog_call(request);
        let value = serde_json::from_str(CStr::from_ptr(response).to_str().unwrap()).unwrap();
        dlog_free(response);
        value
    }
}

/// Sends a command for the folder, together with its other fields.
fn call(folder: &TempDir, command: &str, fields: Value) -> Value {
    let mut request = fields;
    request["folder"] = json!(folder.path());
    request["command"] = json!(command);

    call_raw(CString::new(request.to_string()).unwrap().as_ptr())
}

/// Gets the entries of a successful response.
fn entries(response: &Value) -> Vec<Value> {
    assert_eq!(response.as_object().unwrap().len(), 1, "{}", response);
    response["entries"].as_array().unwrap_or_else(|| panic!("{}", response)).clone()
}

/// Asserts that the response is an error of the given kind with a message.
fn assert_error(response: &Value, kind: &str) {
    assert_eq!(response["error"]["kind"], kind, "{}", response);
    assert!(!response["error"]["message"].as_str().unwrap().is_empty());
    assert_eq!(response.as_object().unwrap().len(), 1);
}

fn entry(from: i64, to: impl Into<Option<i64>>, activity: &str) -> Value {
    json!({ "from": from, "to": to.into(), "activity": activity, "project": "", "tags": [], "comment": "" })
}

fn fill(activity: &str, from: impl Into<Option<i64>>, to: impl Into<Option<i64>>) -> Value {
    json!({ "activity": activity, "project": "", "tags": [], "comment": "", "from": from.into(), "to": to.into() })
}

/// Creates a data folder with three entries of an hour each, with an hour between them.
fn folder_with_entries() -> TempDir {
    let folder = tempfile::tempdir().unwrap();

    for (i, activity) in ["a", "b", "c"].iter().enumerate() {
        let from = TIME + i as i64 * 7200;
        entries(&call(&folder, "fill", fill(activity, from, from + 3600)));
    }

    folder
}

fn content(folder: &TempDir) -> String {
    fs::read_to_string(folder.path().join("entries")).unwrap()
}

#[test]
fn test_read() {
    let folder = folder_with_entries();

    assert_eq!(entries(&call(&folder, "read", json!({}))), [
        entry(TIME, TIME + 3600, "a"), entry(TIME + 7200, TIME + 10800, "b"), entry(TIME + 14400, TIME + 18000, "c")
    ]);
}

#[test]
fn test_read_without_entries_creates_nothing() {
    let folder = tempfile::tempdir().unwrap();
    assert!(entries(&call(&folder, "read", json!({}))).is_empty());
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
}

#[test]
fn test_start_and_fill() {
    let folder = tempfile::tempdir().unwrap();
    let before = Utc::now().timestamp();
    let started = entries(&call(&folder, "start", json!({})));

    assert_eq!(started.len(), 1);
    assert_eq!((&started[0]["to"], &started[0]["activity"]), (&Value::Null, &json!("")));
    assert!((before..=Utc::now().timestamp()).contains(&started[0]["from"].as_i64().unwrap()));

    assert_error(&call(&folder, "start", json!({})), "incomplete");

    // Completes the entry, also without the optional fields.
    let filled = entries(&call(&folder, "fill", json!({ "activity": "a", "project": "p", "tags": ["x", "y z"], "comment": "c" })));
    assert_eq!(filled.len(), 1);
    assert_eq!(filled[0]["from"], started[0]["from"]);
    assert!(filled[0]["to"].as_i64().unwrap() >= before);
    assert_eq!((&filled[0]["project"], &filled[0]["tags"], &filled[0]["comment"]), (&json!("p"), &json!(["x", "y z"]), &json!("c")));
}

#[test]
fn test_fill_keeps_values_of_incomplete_entry() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("entries"), format!("{},0,\"a\",\"p\",\"t\",\"comment\"\n", TIME)).unwrap();
    let filled = entries(&call(&folder, "fill", fill("", None, TIME + 60)));

    assert_eq!(filled, [json!({ "from": TIME, "to": TIME + 60, "activity": "a", "project": "p", "tags": ["t"], "comment": "comment" })]);
}

#[test]
fn test_fill_refuses_start_after_start() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("entries"), format!("{},0,\"\",\"\",\"\",\"\"\n", TIME)).unwrap();
    let before = content(&folder);
    let response = call(&folder, "fill", fill("a", TIME + 60, TIME + 120));

    assert_error(&response, "incomplete");
    let message = response["error"]["message"].as_str().unwrap();
    assert!(message.starts_with("The last entry was started at ") && message.ends_with(" and is incomplete, so the next entry can't have its own start."), "{}", message);
    assert_eq!(content(&folder), before);
}

#[test]
fn test_fill_follows_and_extends_the_last_entry() {
    let folder = folder_with_entries();

    let extended = entries(&call(&folder, "fill", fill("c", None, TIME + 20000)));
    assert_eq!(extended[2..], [entry(TIME + 14400, TIME + 20000, "c")]);
    let added = entries(&call(&folder, "fill", fill("d", None, TIME + 21000)));
    assert_eq!(added[3..], [entry(TIME + 20000, TIME + 21000, "d")]);
}

#[test]
fn test_fill_stores_exact_times() {
    let folder = tempfile::tempdir().unwrap();
    // Several days, and an end just after midnight
    let long = (TIME, TIME + 3 * 86400 + 3601);

    assert_eq!(entries(&call(&folder, "fill", fill("a", long.0, long.1))), [entry(long.0, long.1, "a")]);
    assert_eq!(content(&folder), format!("{},{},\"a\",\"\",\"\",\"\"\n", long.0, long.1));
}

#[test]
fn test_fill_errors() {
    let folder = folder_with_entries();
    let before = content(&folder);
    let future = Utc::now().timestamp() + 1000;

    for (fields, description) in &[
        (fill("", None, None), "no activity"),
        (fill("x", TIME + 30000, TIME + 20000), "ends before its start"),
        (fill("x", TIME + 30000, future), "ends in the future"),
        (fill("x", future, future + 1), "starts in the future"),
        (fill("x", TIME + 30000, 0), "an end of 0"),
        (fill("x", 0, TIME), "a start of 0"),
        (fill("x", TIME + 1800, TIME + 5000), "overlaps"),
        (fill("x", TIME, i64::MAX), "out of range"),
        (json!({ "activity": "x", "project": "", "tags": ["a,b"], "comment": "" }), "tag with a comma"),
        (json!({ "activity": "x", "project": "", "tags": [""], "comment": "" }), "empty tag")
    ] {
        let response = call(&folder, "fill", fields.clone());
        assert_eq!(response["error"]["kind"], "invalid", "{}: {}", description, response);
        assert_eq!(content(&folder), before);
    }

    assert_error(&call(&tempfile::tempdir().unwrap(), "fill", fill("a", None, None)), "noEntry");
}

#[test]
fn test_edit() {
    let folder = folder_with_entries();
    let expected = entry(TIME + 7200, TIME + 10800, "b");
    let changed = json!({ "from": TIME + 3600, "to": TIME + 14400, "activity": "🚀 \"b\"", "project": "a:b\\", "tags": ["c++", "x:y"], "comment": "two\nlines, \u{0} and \"quotes\"\\" });

    let after = entries(&call(&folder, "edit", json!({ "index": 1, "expected": expected, "entry": changed })));
    assert_eq!(after, [entry(TIME, TIME + 3600, "a"), changed, entry(TIME + 14400, TIME + 18000, "c")]);
    assert_eq!(entries(&call(&folder, "read", json!({}))), after);

    // The list is sorted again.
    let moved = entry(TIME + 20000, TIME + 20001, "a");
    let after = entries(&call(&folder, "edit", json!({ "index": 0, "expected": after[0], "entry": moved })));
    assert_eq!(after[2], moved);
}

#[test]
fn test_edit_incomplete_entry() {
    let folder = tempfile::tempdir().unwrap();
    let started = entries(&call(&folder, "start", json!({})))[0].clone();
    let earlier = entry(TIME, None, "a");

    let after = entries(&call(&folder, "edit", json!({ "index": 0, "expected": started, "entry": earlier })));
    assert_eq!(after, [earlier.clone()]);
    let complete = entry(TIME, TIME + 1, "a");
    let after = entries(&call(&folder, "edit", json!({ "index": 0, "expected": earlier, "entry": complete })));
    assert_eq!(after, [complete.clone()]);
    assert_error(&call(&folder, "edit", json!({ "index": 0, "expected": complete, "entry": earlier })), "invalid");
}

#[test]
fn test_edit_and_remove_check_the_expected_entry() {
    let folder = folder_with_entries();
    let before = content(&folder);
    let (a, b) = (entry(TIME, TIME + 3600, "a"), entry(TIME + 7200, TIME + 10800, "b"));

    for (index, expected) in &[(0, &b), (1, &a), (3, &a), (1_000_000, &a), (0, &entry(TIME, TIME + 3601, "a")), (0, &entry(TIME, None, "a"))] {
        assert_error(&call(&folder, "edit", json!({ "index": index, "expected": expected, "entry": a })), "changed");
        assert_error(&call(&folder, "remove", json!({ "index": index, "expected": expected })), "changed");
    }
    assert_error(&call(&folder, "edit", json!({ "index": 0, "expected": a, "entry": entry(TIME, TIME + 7201, "a") })), "invalid");
    assert_error(&call(&folder, "edit", json!({ "index": 0, "expected": a, "entry": entry(TIME, TIME + 3600, "") })), "invalid");
    assert_eq!(content(&folder), before);

    assert_eq!(entries(&call(&folder, "remove", json!({ "index": 1, "expected": b }))), [a, entry(TIME + 14400, TIME + 18000, "c")]);
}

#[test]
fn test_unreadable_file() {
    let folder = folder_with_entries();
    let damaged = content(&folder) + "1,2,\"cut off";
    fs::write(folder.path().join("entries"), &damaged).unwrap();
    let a = entry(TIME, TIME + 3600, "a");

    for (command, fields) in &[
        ("read", json!({})),
        ("start", json!({})),
        ("fill", fill("x", None, None)),
        ("edit", json!({ "index": 0, "expected": a, "entry": a })),
        ("remove", json!({ "index": 0, "expected": a }))
    ] {
        assert_error(&call(&folder, command, fields.clone()), "unreadable");
        assert_eq!(content(&folder), damaged);
    }
}

#[test]
fn test_broken_entry() {
    let folder = folder_with_entries();
    // Overlaps the second entry
    let broken = content(&folder) + &format!("{},{},\"x\",\"\",\"\",\"\"\n", TIME + 7300, TIME + 7400);
    fs::write(folder.path().join("entries"), &broken).unwrap();

    for (command, fields) in &[("read", json!({})), ("start", json!({})), ("fill", fill("x", None, None))] {
        let response = call(&folder, command, fields.clone());
        assert_error(&response, "unreadable");
        let message = response["error"]["message"].as_str().unwrap();
        assert!(message.starts_with("There is a broken entry at line 4 (x from ") && message.contains("): Overlaps b from ") && message.contains(" at line 2 by 00h 01m 40s. Please open "), "{}", message);
        assert_eq!(content(&folder), broken);
    }
}

#[test]
fn test_io_errors() {
    let folder = tempfile::tempdir().unwrap();
    let missing = folder.path().join("missing");
    let request = json!({ "folder": missing, "command": "start" });

    // The library never creates the folder.
    assert_error(&call_raw(CString::new(request.to_string()).unwrap().as_ptr()), "io");
    assert!(!missing.exists());

    // Something that isn't a file has the file's name.
    fs::create_dir(folder.path().join("entries")).unwrap();
    assert_error(&call(&folder, "read", json!({})), "io");
}

#[test]
fn test_malformed_requests() {
    let folder = tempfile::tempdir().unwrap();
    let path = json!(folder.path()).to_string();

    assert_error(&call_raw(ptr::null()), "internal");
    assert_error(&call_raw(b"{\"folder\": \"\xff\"}\0".as_ptr().cast()), "internal");

    for request in &[
        String::new(),
        String::from("{"),
        String::from("[]"),
        String::from("null"),
        "[".repeat(100_000),
        String::from(r#"{"command": "read"}"#),
        String::from(r#"{"folder": "relative/path", "command": "read"}"#),
        String::from(r#"{"folder": "", "command": "read"}"#),
        format!(r#"{{"folder": {}}}"#, path),
        format!(r#"{{"folder": {}, "command": "unknown"}}"#, path),
        format!(r#"{{"folder": {}, "command": "fill"}}"#, path),
        format!(r#"{{"folder": {}, "command": "fill", "activity": 5, "project": "", "tags": [], "comment": ""}}"#, path),
        format!(r#"{{"folder": {}, "command": "remove", "index": -1, "expected": {}}}"#, path, entry(1, 2, "a")),
        // Unknown fields
        format!(r#"{{"folder": {}, "command": "read", "form": 1}}"#, path),
        format!(r#"{{"folder": {}, "command": "start", "form": 1}}"#, path),
        format!(r#"{{"folder": {}, "command": "fill", "activity": "a", "project": "", "tags": [], "comment": "", "form": 1}}"#, path),
        format!(r#"{{"folder": {}, "command": "remove", "index": 0, "expected": {{"from": 1, "to": 2, "activity": "a", "project": "", "tags": [], "comment": "", "x": 1}}}}"#, path),
        // A missing end isn't the same as null
        format!(r#"{{"folder": {}, "command": "remove", "index": 0, "expected": {{"from": 1, "activity": "a", "project": "", "tags": [], "comment": ""}}}}"#, path)
    ] {
        assert_error(&call_raw(CString::new(request.as_str()).unwrap().as_ptr()), "internal");
    }

    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
}

#[test]
fn test_free_accepts_null() {
    unsafe { dlog_free(ptr::null_mut()) }
}
