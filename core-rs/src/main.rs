mod album;
mod backup;
mod cli;
mod config;
mod ftp;
mod push;
mod rom;
mod store;
use anyhow::Result;
use clap::Parser;
use cli::{Cli, Command::*};
use serde_json::{json, Value};
use std::{
    io::{self, Write},
    process::ExitCode,
};

fn emit(value: &Value) -> Result<()> {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, value)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}
fn run(cli: Cli) -> Result<Value> {
    match &cli.command {
        StoreCatalog { refresh, scan_sd } => store::catalog(&cli, *refresh, *scan_sd),
        StorePreview { pkg_name } => store::preview(&cli, pkg_name),
        StoreInstall {
            pkg_name,
            overwrite_configs,
        } => store::install(&cli, pkg_name, *overwrite_configs),
        StoreUninstall { pkg_name, nro_only } => store::uninstall(&cli, pkg_name, *nro_only),
        StoreFavorite { pkg_name, state } => store::favorite(pkg_name, state == "on"),
        StoreClearCache => store::clear(),
        BackupList => backup::list(),
        BackupConfig => backup::create(&cli),
        BackupRestore { backup_id } => backup::restore(&cli, backup_id),
        BackupDelete { backup_id } => backup::delete(backup_id),
        HomeList => ftp::home::overview(&cli),
        CleanNsp { filenames } => ftp::home::clean(&cli, filenames),
        UploadMod { tid, local_dir } => ftp::transfer::upload_mod(&cli, tid, local_dir),
        UsbProbe => Ok(probe()),
        DeviceStatus => Ok(ftp::status(&cli)),
        FsUpload {
            remote_dir,
            local_paths,
        } => ftp::transfer::upload(&cli, remote_dir, local_paths),
        FsDownload {
            remote_path,
            local_dest,
            dir,
        } => ftp::transfer::download(&cli, remote_path, local_dest, *dir),
        Inspect { paths } => rom::Inspector::new(&cli).inspect_all(paths),
        Rename { path } => rom::Inspector::new(&cli).rename(path),
        Split {
            path,
            out_dir,
            restore_cart_dist,
            fat32,
        } => {
            let mode = if *fat32 {
                rom::export::Mode::Fat32
            } else {
                rom::export::Mode::Split {
                    restore: *restore_cart_dist,
                }
            };
            rom::export::run(&cli, path, out_dir, mode)
        }
        Normalize { path, out_dir } => {
            rom::export::run(&cli, path, out_dir, rom::export::Mode::Normalize)
        }
        FsList { .. }
        | FsMkdir { .. }
        | FsRename { .. }
        | FsDelete { .. }
        | FsReadText { .. }
        | FsWriteText { .. } => ftp::execute(&cli),
        Push {
            storage,
            force,
            paths,
        } => push::run(&cli, storage, *force, paths),
        AlbumList => album::list(),
        AlbumThumbs { cache_dir, ids } => album::thumbs(cache_dir, ids),
        AlbumFetch { id, local_dest } => album::fetch(id, local_dest),
        AlbumExport {
            out_dir,
            organize,
            ids,
        } => album::export(out_dir, organize, ids),
    }
}

fn probe() -> Value {
    use nusb::MaybeFuture;
    let devices: Vec<_> = nusb::list_devices()
        .wait()
        .into_iter()
        .flatten()
        .filter(|d| d.vendor_id() == 0x057e)
        .map(|d| {
            let id = d.product_id();
            let mode = match id {
                0x2061 => "Switch 2 相册".to_owned(),
                0x201d => "MTP (SeedSwap / Sphaira)".to_owned(),
                _ => format!("Nintendo USB (0x{id:04x})"),
            };
            json!({"vid":"057e","pid":format!("{id:04x}"),"mode":mode})
        })
        .collect();
    let mtp_ready = devices.iter().any(|d| d["pid"] == "201d");
    let album_ready = devices.iter().any(|d| d["pid"] == "2061");
    json!({"ok":true,"usb_devices":devices,"usb_mtp_ready":mtp_ready,"usb_album_ready":album_ready})
}
fn main() -> ExitCode {
    match run(Cli::parse()).and_then(|v| emit(&v)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = emit(&json!({"ok":false,"event":"error","error":format!("{err:#}")}));
            ExitCode::FAILURE
        }
    }
}
