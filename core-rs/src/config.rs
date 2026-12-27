use crate::cli::Cli;
use anyhow::{Context, Result};
use std::{env, path::PathBuf};
pub fn home() -> Result<PathBuf> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .context("无法定位用户目录")
}
pub fn keys(cli: &Cli) -> Option<PathBuf> {
    [
        cli.keys.clone(),
        home().ok().map(|p| p.join(".switch/prod.keys")),
        env::current_exe()
            .ok()
            .map(|p| p.with_file_name("prod.keys")),
    ]
    .into_iter()
    .flatten()
    .find(|p| p.is_file())
}
