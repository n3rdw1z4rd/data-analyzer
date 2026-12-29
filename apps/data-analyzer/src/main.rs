//! data-analyzer: explore large networks in 3D.

// Windows would open a console next to the window otherwise.
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod app;
mod bench;
mod color;
mod columns;
mod comparison;
mod dataset;
mod dependencies;
mod detail;
mod groups;
mod jobs;
mod key_nodes;
mod links;
mod oddities;
mod palette;
mod pins;
mod recent;
mod repository;
mod rescue;
mod scale;
mod sources;
mod table;
mod timeline;
mod versions;

use std::path::PathBuf;
use std::sync::Arc;

use da_core::generate::Planted;
use da_core::sample::Sample;
use da_render::NetworkRenderer;
use eframe::{egui, egui_wgpu, wgpu};

/// The icon for the window. Without one, eframe would show its own, even in place of a
/// package's. On a Mac it has room around it, like all icons there.
const ICON: &[u8] = if cfg!(target_os = "macos") {
    include_bytes!("../icons/mac.png")
} else {
    include_bytes!("../icons/256x256.png")
};

const HELP: &str = "\
data-analyzer: explore large networks in 3D

Usage: data-analyzer [options] [files]

A file is a saved .network, a table (.csv, .tsv), a workbook (.xlsx, .xls, .ods), an SQLite
database (.db, .sqlite), a network from another program (.graphml, .gexf, .json) or a
Cargo.lock. Several are opened as versions of one network. A folder is opened with
its files as nodes. Without any, it goes on with the last session. With one of these, it
makes up rows of sample data:

  --rows N          rows to make up (default 2000)
  --seed N          random seed (default 42)

With one of these, it makes up a network with links instead, to measure speed:

  --nodes N         nodes to generate (default 100000)
  --links N         links to generate (default 500000)
  --communities N   planted communities (default 40)
  --bench           measure drawing speed (about a minute), print it and quit
";

/// What the command line asked for.
struct Args {
    files: Vec<PathBuf>,
    /// The rows to make up instead of files, if that's what was asked for.
    sample: Option<Sample>,
    /// The network to make up instead, if that's what was asked for.
    planted: Option<Planted>,
    bench: bool,
}

impl Args {
    /// What to make up: the usual, until an option says otherwise.
    fn planted(&mut self) -> &mut Planted {
        self.planted.get_or_insert_default()
    }

    fn sample(&mut self) -> &mut Sample {
        self.sample.get_or_insert_default()
    }
}

/// `Ok(None)` means help was asked for.
fn parse(mut args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut out = Args {
        files: Vec::new(),
        sample: None,
        planted: None,
        bench: false,
    };
    while let Some(name) = args.next() {
        // Rust: a closure that borrows `args` mutably, only while a number is read.
        let mut number = || -> Result<u64, String> {
            let text = args.next().ok_or(format!("{name} needs a number"))?;
            text.replace('_', "")
                .parse()
                .map_err(|_| format!("{name}: {text:?} isn't a number"))
        };
        let small = |n: u64| u32::try_from(n).map_err(|_| format!("{n} is too big"));
        match name.as_str() {
            "--nodes" => out.planted().nodes = small(number()?)?,
            "--links" => out.planted().links = small(number()?)?,
            "--communities" => out.planted().communities = small(number()?)?,
            "--rows" => out.sample().rows = small(number()?)?,
            // For whichever of the two it is.
            "--seed" => out.sample().seed = number()?,
            "--bench" => {
                out.planted();
                out.bench = true;
            }
            "--help" | "-h" => return Ok(None),
            _ if name.starts_with('-') => return Err(format!("unknown option {name:?}")),
            _ => out.files.push(name.into()),
        }
    }
    if let (Some(planted), Some(sample)) = (&mut out.planted, &out.sample) {
        planted.seed = sample.seed;
    }
    Ok(Some(out))
}

fn main() -> eframe::Result {
    let args = match parse(std::env::args().skip(1)) {
        Ok(Some(args)) => args,
        Ok(None) => {
            print!("{HELP}");
            return Ok(());
        }
        Err(e) => {
            eprintln!("{e}\n\n{HELP}");
            std::process::exit(2);
        }
    };

    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    // No OpenGL: it lacks the storage buffers the renderer needs.
    setup.instance_descriptor.backends =
        wgpu::Backends::from_env().unwrap_or(wgpu::Backends::PRIMARY);
    setup.device_descriptor = Arc::new(|adapter| wgpu::DeviceDescriptor {
        label: Some("data-analyzer"),
        required_features: adapter.features() & NetworkRenderer::OPTIONAL_FEATURES,
        ..Default::default()
    });
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("data-analyzer")
            // Linux finds the menu entry, and so the icon, by this name.
            .with_app_id("data-analyzer")
            .with_icon(eframe::icon_data::from_png_bytes(ICON).unwrap_or_default())
            .with_inner_size([1440.0, 900.0]),
        wgpu_options: egui_wgpu::WgpuConfiguration {
            wgpu_setup: setup.into(),
            ..Default::default()
        },
        ..Default::default()
    };
    eframe::run_native(
        "data-analyzer",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::App::new(
                cc,
                args.files,
                args.sample,
                args.planted,
                args.bench,
            )?))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Result<Option<Args>, String> {
        parse(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn reads_options() {
        let a = run(&["--nodes", "1_000", "--bench", "--seed", "7"])
            .unwrap()
            .unwrap();
        let planted = a.planted.unwrap();
        assert_eq!((planted.nodes, planted.seed, a.bench), (1000, 7, true));
        assert!(run(&["--bench"]).unwrap().unwrap().planted.is_some());
        let a = run(&["--rows", "50", "--seed", "3"]).unwrap().unwrap();
        assert!(a.planted.is_none());
        let sample = a.sample.unwrap();
        assert_eq!((sample.rows, sample.seed), (50, 3));
        // Then it's up to the last session.
        assert!(run(&[]).unwrap().unwrap().sample.is_none());
        assert!(run(&["-h"]).unwrap().is_none());
        let files = run(&["1.csv", "2.csv"]).unwrap().unwrap().files;
        assert_eq!(files, ["1.csv", "2.csv"].map(PathBuf::from));
    }

    #[test]
    fn the_icon_can_be_read() {
        let icon = eframe::icon_data::from_png_bytes(ICON).unwrap();
        assert_eq!(icon.width, icon.height);
        assert!(icon.width >= 256);
    }

    #[test]
    fn explains_bad_options() {
        for bad in [
            &["--nodes"][..],
            &["--nodes", "x"],
            &["--links", "5000000000"],
            &["--what"],
        ] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }
}
