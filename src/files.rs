use std::{io::ErrorKind, path::PathBuf};
use crate::store::Store;

const DLOG_ENV_VAR: &str = "DLOG_PATH";

/// Finds dlog's data folder and creates it if necessary, unless it was set explicitly.
fn folder() -> Result<PathBuf, std::io::Error> {
    if let Ok(path) = std::env::var(DLOG_ENV_VAR) {
        return Ok(PathBuf::from(path));
    }

    let base: Result<PathBuf, std::io::Error> = dirs::data_dir()
        .ok_or_else(|| std::io::Error::new(ErrorKind::NotFound, "Could not locate appropriate dlog directory. This is most likely not your fault. To fix this problem, try defining the path dlog should use to store your entries explicitly in the environment variable DLOG_PATH."));

    let mut path = base?;

    path.push("dlog");

    if !path.is_dir() {
        std::fs::create_dir(path.clone())?;
    }

    Ok(path)
}

/// Gets the entries in dlog's data folder.
pub fn store() -> Result<Store, std::io::Error> {
    folder().map(Store::new)
}
