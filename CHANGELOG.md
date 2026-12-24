# Changelog

All items marked as "**changed**", "**removed**", or "**renamed**" are likely to
be breaking changes. Before 1.0.0, these changes will **not be announced** and
will only be documented in this file, so please make sure to read it thoroughly
if you wish to upgrade.

## [0.2.0](https://github.com/cengels/dlog/compare/v0.1.2...v0.2.0) - 2026-12-23

- **Changed**: dlog is now licensed under the MIT license instead of the GPLv3
- **Added**: subcommand `dlog count` with the same syntax as `dlog summary` but
  printing total entry counts rather than summed up entry durations
- **Added**: option `dlog summary -h`/`--hours` that will hide the day component
  of a duration (e.g. `05d 12h 00m 00s` becomes `132h 00m 00s` if `-h` is
  specified)
- **Changed**: durations printed by `dlog summary` no longer show the minute
  component if the duration is < 1 minute (e.g. `00m 50s` becomes `50s` but
  `12h 00m 05s` stays as-is)
- **Changed**: `dlog` now exits with code 2 if the arguments are wrong and with
  code 1 on any other error (previously, most errors exited with code 0)
- **Changed**: quotes in the `entries` file are now written as `""`, as in
  standard CSV, instead of `\"`. Existing files stay readable
- **Changed**: before converting the quotes in an existing file, dlog copies it
  to `entries.bak`
- **Changed**: `dlog fill` refuses an entry that overlaps another one, and tags
  that contain a comma
- **Changed**: every command fails if the `entries` file contains an entry that
  makes no sense or overlaps another one, and names the entry
- **Changed**: `dlog fill` can't have a start of its own (`--from`, or `--to` with
  `--duration`) after `dlog start`
- **Changed**: entries are kept sorted by their start
- **Added**: subcommand `dlog last`, which lists only the last entry of each
  activity and project. With `--activity`, projects make no difference, and with
  `--tags`, tags make one as well
- **Added**: dlog can be used as a native library by other programs, with a JSON
  interface
- **Added**: subcommand `dlog update`, which changes a past entry. Without
  arguments, it opens a list to select an entry and edit it in a form. `dlog
  update -5` opens the form of the fifth-to-last entry, and `dlog update -5
  <edit>` changes it directly, where `<edit>` has the syntax of `dlog fill`
- **Changed**: `dlog remove` takes a negative number (`dlog remove -2` instead of
  `dlog remove 2`). Zero and positive numbers are errors
- **Added**: option `--json` for `dlog log`, `dlog last`, `dlog summary`, and
  `dlog count`
- **Added**: dlog now runs on Windows, where it uses `less` as the pager if it is
  installed
- **Added**: ready-made programs for Windows, Linux, and macOS with each release
- **Added**: times can be given without seconds (`10:30`) and as
  `yesterday at <time>`
- **Changed**: `dlog log` shows tags as `+rust +tests` instead of `[rust, tests]`,
  and also lists the incomplete entry
- **Changed**: equal values in `dlog summary` and `dlog count` are sorted by name
- **Changed**: `dlog fill --from` can create the very first entry
- **Changed**: a `+` starts a tag only at the start of a word, so `c++ practice` is
  an activity and `+c++` a tag
- **Fixed**: a colon in a tag (`+ticket:42`) was taken for the start of a project
- **Fixed**: text with quotes, or with a backslash at its end, damaged the
  `entries` file
- **Fixed**: if two commands changed the entries at the same time, one of the
  changes could get lost
- **Fixed**: a change replaced a symbolic link to the `entries` file, and reset
  the permissions of the file
- **Fixed**: an unreadable `entries` file was treated as empty, and overwritten
  by the next change. It is now an error that names the damaged line
- **Fixed**: `dlog fill --to` moved a time with a date back a day if the entry
  lasted more than a day. Only a time without a date is moved now
- **Fixed**: `dlog log` listed entries under the date in UTC instead of the local
  date
- **Fixed**: redirected output contained color codes, and `NO_COLOR` was ignored
- **Fixed**: `dlog log --comments` indented only the first line of a comment
- **Fixed**: `dlog log` didn't align the activity and project of an entry that
  ended on another day
- **Fixed**: `dlog count` printed `1 entries`
- **Fixed**: `dlog remove` refused to remove the oldest entry, and crashed if the
  number was larger than the number of entries
- **Fixed**: very large numbers in times and durations, and an invalid number of
  weeks in a duration, crashed dlog
- **Fixed**: a local time that is skipped when the clock is set forward was
  silently replaced. It is now an error
- **Fixed**: `dlog fill -n` left an incomplete entry behind
- **Fixed**: `dlog fill` started at the end of the wrong entry, and `dlog log`,
  `dlog summary`, and `dlog count` missed entries, if entries had been added out
  of order

## [0.1.2](https://github.com/cengels/dlog/compare/v0.1.1...v0.1.2) - 2021-04-23

- **Added**: option `-d`/`--duration` now accepts a temporal expression similar
  to `-t`/`--to` and `-f`/`--from`
  ([commit](https://github.com/cengels/dlog/commit/23098625239be06ba563171b45576c656816e940))
- **Added**: option `-n`/`--new` on `fill` forces dlog to always create a new entry,
  even if the content of the entry is identical to the last entry
  ([commit](https://github.com/cengels/dlog/commit/976768b6f9c57c2c5916d9a80acebbaf9629cea8))
- **Fixed**: output for `dlog fill` showed an incorrect added duration when used
  on an incomplete entry created through `dlog start`
  ([commit](https://github.com/cengels/dlog/commit/5d2a830532b04a8d7bd6e56394ab472503dfa7e0))
- **Fixed**: *no such file* error when initially running any command while the
  `entries` file has not yet been created
  ([commit](https://github.com/cengels/dlog/commit/fa2785b8420e69f2bc071d856a086d576d060af6))

## [0.1.1](https://github.com/cengels/dlog/compare/v0.1.0...v0.1.1) - 2021-01-14

- **Added**: identical entries during `dlog fill` now automatically merge
  with each other as if `dlog fill -u` were called
  ([commit](https://github.com/cengels/dlog/commit/09e167a487bfb8f2c0ccb46707760afc083096f5))
- **Fixed**: display of negative delta durations for `dlog fill -u`
  ([commit](https://github.com/cengels/dlog/commit/feffdcfc9e21ef942d4acf472de515b56cd0a908))
- **Fixed**: `dlog summary` not converting to UTC time correctly when using the flags
  `-d`, `-w`, `-y`, and `-a`.
  ([commit](https://github.com/cengels/dlog/commit/41ce60ab9a82d55e26492181c5fd2256e89ab72d))
- **Fixed**: comment filter not working for `dlog summary -c <comment>`
  ([commit](https://github.com/cengels/dlog/commit/28892b96a36915e9b6cc79799469b44b0da49260))
- **Fixed**: `dlog start` followed by `dlog fill` no longer causes an error
  ([commit](https://github.com/cengels/dlog/commit/af16dd2385a507c520dc88a4366c3c9a8b8278c6))

## [0.1.0](https://github.com/cengels/dlog/releases/tag/v0.1.0) - 2020-12-18

- Initial release
