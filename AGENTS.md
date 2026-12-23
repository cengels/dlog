# AGENTS.md

## The user's data

- Never read or change the user's real entries, directly or through `dlog`. They are in the folder that `DLOG_PATH` names in the user's shell; dlog's default data folder is off limits as well.
- Run `dlog` (installed or built) only with `DLOG_PATH` set to a scratch folder in the same command. Check that the folder's path isn't empty first.
