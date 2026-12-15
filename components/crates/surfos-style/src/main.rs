// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use surfos_style::{
    apply_edits, browser_style_marker, config_edits, list_styles, load_style, set_wallpaper_line,
    wallpaper_uri,
};

#[derive(Parser)]
#[command(name = "surfos-wardrobe", about = "Switch the SurfOS desktop style")]
struct Cli {
    /// System share tree. Defaults to /usr/share.
    #[arg(long, default_value = "/usr/share")]
    share: PathBuf,
    /// Home directory whose desktop config is updated.
    #[arg(long)]
    home: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List the styles shipped on the immutable system image.
    List,
    /// Apply one system style. Styles outside the share tree are ignored.
    Apply { id: String },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::List => match list_styles(&cli.share) {
            Ok(styles) => {
                for style in styles {
                    println!(
                        "{}\t{}\t{}\t{}",
                        style.id, style.completeness, style.era, style.summary
                    );
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("{err}");
                ExitCode::from(1)
            }
        },
        Cmd::Apply { id } => {
            let style = match load_style(&cli.share, &id) {
                Ok(style) => style,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            let home = cli.home.unwrap_or_else(|| {
                env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("."))
            });
            let config = home.join(".config");
            if let Err(err) = fs::create_dir_all(&config) {
                eprintln!("could not create config directory: {err}");
                return ExitCode::from(1);
            }
            let edits = config_edits(&style);
            for file in ["kdeglobals", "kwinrc", "plasmarc", "kcminputrc"] {
                let path = config.join(file);
                let original = fs::read_to_string(&path).unwrap_or_default();
                let relevant: Vec<_> = edits
                    .iter()
                    .filter(|edit| edit.file == file)
                    .cloned()
                    .collect();
                if let Err(err) = fs::write(&path, apply_edits(&original, &relevant)) {
                    eprintln!("could not write {}: {err}", path.display());
                    return ExitCode::from(1);
                }
            }
            let uri = match wallpaper_uri(&style) {
                Ok(uri) => uri,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            let panel = config.join("plasma-org.kde.plasma.desktop-appletsrc");
            let original = fs::read_to_string(&panel).unwrap_or_default();
            if let Err(err) = fs::write(&panel, set_wallpaper_line(&original, &uri)) {
                eprintln!("could not write wallpaper: {err}");
                return ExitCode::from(1);
            }
            let marker = match browser_style_marker(&style.id) {
                Ok(marker) => marker,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            if let Err(err) = fs::write(config.join("surfos-browser-style"), marker) {
                eprintln!("could not write browser style: {err}");
                return ExitCode::from(1);
            }
            println!("applied {}", style.display_name);
            ExitCode::SUCCESS
        }
    }
}
