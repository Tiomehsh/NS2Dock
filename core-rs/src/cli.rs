use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(version, about = "NS2Dock core CLI")]
pub struct Cli {
    #[arg(long, env = "NS2_SWITCH_IP", default_value = "")]
    pub ip: String,
    #[arg(long, default_value_t = 5000)]
    pub port: u16,
    #[arg(long)]
    pub keys: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    Inspect {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    Rename {
        path: PathBuf,
    },
    Split {
        path: PathBuf,
        out_dir: PathBuf,
        #[arg(long)]
        restore_cart_dist: bool,
        /// Split into raw FAT32-size parts instead of separating titles.
        #[arg(long, conflicts_with = "restore_cart_dist")]
        fat32: bool,
    },
    Normalize {
        path: PathBuf,
        out_dir: PathBuf,
    },
    Push {
        #[arg(long,value_parser=["nand","sd","mtp_nsp","ftp_nsp"],default_value="nand")]
        storage: String,
        #[arg(long)]
        force: bool,
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    DeviceStatus,
    UsbProbe,
    HomeList,
    CleanNsp {
        #[arg(required = true)]
        filenames: Vec<String>,
    },
    UploadMod {
        tid: String,
        local_dir: PathBuf,
    },
    StoreCatalog {
        #[arg(long)]
        refresh: bool,
        #[arg(long)]
        scan_sd: bool,
    },
    StorePreview {
        pkg_name: String,
    },
    StoreInstall {
        pkg_name: String,
        #[arg(long)]
        overwrite_configs: bool,
    },
    StoreUninstall {
        pkg_name: String,
        #[arg(long)]
        nro_only: bool,
    },
    StoreFavorite {
        pkg_name: String,
        #[arg(value_parser=["on","off"])]
        state: String,
    },
    StoreClearCache,
    FsList {
        #[arg(default_value = "/")]
        path: String,
    },
    FsMkdir {
        path: String,
    },
    FsRename {
        old_path: String,
        new_path: String,
    },
    FsDelete {
        path: String,
        #[arg(long)]
        dir: bool,
    },
    FsReadText {
        path: String,
    },
    FsWriteText {
        path: String,
        local_file: PathBuf,
    },
    FsUpload {
        remote_dir: String,
        #[arg(required = true)]
        local_paths: Vec<PathBuf>,
    },
    FsDownload {
        remote_path: String,
        local_dest: PathBuf,
        #[arg(long)]
        dir: bool,
    },
    BackupList,
    BackupConfig,
    BackupRestore {
        backup_id: String,
    },
    BackupDelete {
        backup_id: String,
    },
    AlbumList,
    AlbumThumbs {
        #[arg(long)]
        cache_dir: PathBuf,
        #[arg(required = true)]
        ids: Vec<String>,
    },
    AlbumFetch {
        id: String,
        local_dest: PathBuf,
    },
    AlbumExport {
        #[arg(long)]
        out_dir: PathBuf,
        #[arg(long, value_parser = ["flat", "game", "date"], default_value = "game")]
        organize: String,
        #[arg(required = true)]
        ids: Vec<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    #[test]
    fn swift_arguments() {
        Cli::command().debug_assert();
        let cases = [
            "inspect one two",
            "rename file",
            "split file output --restore-cart-dist",
            "normalize file output",
            "push --storage mtp_nsp --force one two",
            "device-status",
            "usb-probe",
            "home-list",
            "clean-nsp a b",
            "upload-mod tid dir",
            "store-catalog --refresh --scan-sd",
            "store-preview name",
            "store-install name --overwrite-configs",
            "store-uninstall name --nro-only",
            "store-favorite name off",
            "store-clear-cache",
            "fs-list",
            "fs-mkdir folder",
            "fs-rename from to",
            "fs-delete folder --dir",
            "fs-read-text file",
            "fs-write-text file local",
            "fs-upload / a b",
            "fs-download /from to --dir",
            "backup-list",
            "backup-config",
            "backup-restore id",
            "backup-delete id",
            "album-list",
            "album-thumbs --cache-dir cache id1 id2",
            "album-fetch id1 out.jpg",
            "album-export --out-dir out --organize game id1",
        ];
        assert_eq!(cases.len(), Cli::command().get_subcommands().count());
        for case in cases {
            let args = [
                "ns2dock-core",
                "--ip",
                "",
                "--port",
                "5000",
                "--keys",
                "path with spaces",
            ];
            Cli::try_parse_from(args.into_iter().chain(case.split_whitespace())).unwrap();
        }
        for case in [
            "inspect",
            "push --storage bad file",
            "fs-upload /",
            "store-favorite pkg yes",
        ] {
            assert!(
                Cli::try_parse_from(std::iter::once("core").chain(case.split_whitespace()))
                    .is_err()
            );
        }
    }
}
