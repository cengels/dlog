<h1 align="center">dlog</h1>

<p align="center">Inverted command line time tracking.</p>

### Not another time tracking application!

Yes. Another time tracking application. Rejoice, for all your time tracking needs will finally be satisfied.

### What makes this one different?

The mentality and core concept. In most time tracking applications you have to specify an activity or project
when you start tracking your time on it. In other words: you need to already know what you'll be doing *before* you're doing it.

In dlog, you don't need to specify an activity or project until you're ready to *stop* the entry.
The general flow, therefore, looks like this:

```bash
dlog start  # starts a new incomplete time entry
dlog fill shower  # after you're done showering
dlog fill breakfast:toast  # "breakfast" is the activity, "toast" is the project
dlog fill workout -m "Good workout today."
dlog fill checking emails
dlog fill coding:dlog +rust +tests  # "rust" and "tests" are tags
# Oops! I took a break but forgot to track it!
dlog fill reddit --to "10 minutes ago"
dlog fill ...
```

This kind of workflow personally suits me better, but if you prefer to specify what you're doing when you start doing it
rather than when you stop, I recommend [watson](https://github.com/TailorDev/Watson).

### Features

- "inverted" time tracking (specify an activity when you stop tracking, not when you start)
- print a tabular history of all your past time entries (`dlog log`)
- print only the last entry of each activity and project (`dlog last`)
- print a (optionally filtered) summary showing you a summarized report of where you
  spend your time in a given time frame (`dlog summary`), or how many entries you
  have made (`dlog count`)
- edit or remove any past entry (`dlog update`, `dlog remove`)
- print everything as JSON for use in other programs (`--json`)
- use dlog from your own program as a [native library](#native-library)
- blazingly fast performance even when dealing with tens of thousands of time entries

Feel free to open an issue if you'd like to request a new feature or improvement!

### Installation

If you have Rust installed, the easiest and recommended way to install dlog is via:

```bash
cargo install dlog --locked
```

If you don't have Rust installed, download `dlog-cli-<platform>.zip` for your platform from the
[Releases](https://github.com/cengels/dlog/releases) section and put the program it contains into a
folder in your `PATH`. The platforms are `windows-x64`, `linux-x64` (glibc 2.35 or newer),
`macos-arm64`, and `macos-x64`. The SHA-256 hashes of all files are in `SHA256SUMS`.

### Changing past entries

```bash
dlog update  # opens a list of all entries: select one and press Enter to edit it
dlog update coding:dlog  # the same, but only lists the entries that match the filter
dlog update -5  # opens the fifth-to-last entry directly
dlog update -1 coding:dlog +rust  # changes the last entry without opening anything
dlog update -2 --from 10:30 --to 11:00  # what you don't specify stays as it is
dlog remove  # removes the last entry
dlog remove -2  # removes the second-to-last entry
```

Entries can't overlap: dlog refuses a change that would make an entry overlap another one.

After `dlog start`, the next `dlog fill` completes the started entry, so it can't have a start of its own
(`--from`, or `--to` with `--duration`). To correct the start, use `dlog update -1 --from <time>`.

### Output

`dlog log`, `dlog last`, `dlog summary`, and `dlog count` show their output in a pager: the one in the
environment variable `PAGER` or else `more` (on Windows: `less`, if it is installed). To turn it off,
use `-P` or set the environment variable `NOPAGER`.

With `--json`, they print JSON instead. Times are in ISO 8601, durations in seconds:

```bash
dlog log --limit 1 --json
# {"entries":[{"from":"2026-12-20T10:00:00+01:00","to":"2026-12-20T11:30:00+01:00","activity":"coding","project":"dlog","tags":["rust"],"comment":""}]}
```

### Entry structure

Entries are stored in CSV (specify a custom directory by setting the environment variable `DLOG_PATH`)
and share the following structure:

```
timestamp_start, timestamp_end, activity, project, tags, message
```

The activity is the base component of each time entry, making it the only mandatory argument when using
`dlog fill`. If you generally think in terms of projects and not activities, it may help you to come up
with the most general activity you can think of for a set of projects. For instance, "work" as an activity
for all work-related projects. This allows you to efficiently group a set of entries, which is useful for
filtering in `dlog summary`.

The timestamps are in UNIX seconds, and the end of an incomplete entry is `0`. Tags are separated by
commas, so a tag can't contain one. The entries are sorted by their start.

If you change the file by hand and an entry then makes no sense, every command fails and names that entry
until you fix it. That is the case if its start is missing, it ends before it starts, one of its times is
more than five minutes in the future, a tag is empty, it is complete but has no activity, or it overlaps
another entry.

While dlog changes the entries, there is a file `entries.lock` in the same folder, and other programs that
use dlog wait. If one is left over from a crash, the next change takes it over after five seconds.

Up to version 0.1.2, dlog wrote quotes in a way that other programs can't read. It still reads such
files, and converts them with the first change. Before that, it copies the file to `entries.bak`.

### Native library

Other programs can use dlog without starting a process, through a native library with a C interface.
Each release has it as `dlog-library-<platform>.zip`, which contains `dlog.dll`, `libdlog.so`, or
`libdlog.dylib`. There are two functions:

```c
char* dlog_call(const char* request);  // runs a command
void dlog_free(char* response);        // frees a response of dlog_call
```

Requests and responses are JSON in UTF-8. Every request needs `folder`, the absolute path of an existing
folder with the entries (the library ignores `DLOG_PATH`), and `command`:

| `command` | Other fields |
|---|---|
| `read` | |
| `start` | |
| `fill` | `activity`, `project`, `tags`, `comment`, and optionally `from` and `to` |
| `edit` | `index`, `expected`, `entry` |
| `remove` | `index`, `expected` |

An entry is `{"from", "to", "activity", "project", "tags", "comment"}`, with times in UNIX seconds. `to` is
`null` while the entry is incomplete, but can't be missing. `index` is the position of the entry, starting at 0, and `expected`
the entry as you last saw it, so that you never change another one by mistake.

`fill` works like `dlog fill`: it completes an incomplete last entry, where empty values keep those of
the entry; it extends the last entry if everything but the times is identical; and otherwise, it adds
an entry that starts where the last one ended. If you specify `from`, the new entry starts there, and
the last entry is only extended if `from` is its start. While the last entry is incomplete, `from` is an error.

Several programs and threads can use the same folder at the same time. A change waits until the others
are done.

The response to a successful command is `{"entries": [...]}` with all entries after the command. If the
command fails, nothing is changed, and the response is `{"error": {"kind", "message"}}`:

| `kind` | Meaning |
|---|---|
| `unreadable` | the file with the entries can't be read as CSV, or an entry in it makes no sense or overlaps another one |
| `changed` | the entry at `index` isn't `expected` |
| `invalid` | the values are refused, for example because the entry would overlap another one |
| `incomplete` | `start`, or `fill` with `from`, while the last entry is incomplete |
| `noEntry` | there is no entry to work on |
| `io` | reading or writing the file failed |
| `internal` | any other failure, such as a malformed request or one with an unknown field |
