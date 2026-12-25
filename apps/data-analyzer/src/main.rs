//! data-analyzer: explore large networks in 3D.

mod app;
mod bench;
mod colour;
mod columns;
mod dataset;
mod dependencies;
mod detail;
mod groups;
mod jobs;
mod key_nodes;
mod oddities;
mod pins;
mod rescue;
mod table;
mod timeline;
mod versions;

use std::path::PathBuf;
use std::sync::Arc;

use da_core::generate::Planted;
use da_render::NetworkRenderer;
use eframe::{egui, egui_wgpu, wgpu};

const HELP: &str = "\
data-analyzer: explore large networks in 3D

Usage: data-analyzer [options] [file]

file is a saved .network, a Cargo.lock, or a .csv or .tsv with one link per row.
Without one, a sample network is generated:

  --nodes N         nodes to generate (default 100000)
  --links N         links to generate (default 500000)
  --communities N   planted communities (default 40)
  --seed N          random seed (default 1)
  --bench           measure drawing speed (about a minute), print it and quit
";

/// What the command line asked for.
struct Args {
    file: Option<PathBuf>,
    planted: Planted,
    bench: bool,
}

/// `Ok(None)` means help was asked for.
fn parse(mut args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut out = Args {
        file: None,
        planted: Planted::default(),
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
            "--nodes" => out.planted.nodes = small(number()?)?,
            "--links" => out.planted.links = small(number()?)?,
            "--communities" => out.planted.communities = small(number()?)?,
            "--seed" => out.planted.seed = number()?,
            "--bench" => out.bench = true,
            "--help" | "-h" => return Ok(None),
            _ if name.starts_with('-') => return Err(format!("unknown option {name:?}")),
            _ if out.file.is_some() => return Err("only one file can be opened".into()),
            _ => out.file = Some(name.into()),
        }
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
                args.file,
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
        assert_eq!((a.planted.nodes, a.planted.seed, a.bench), (1000, 7, true));
        assert!(run(&["-h"]).unwrap().is_none());
        let file = run(&["Cargo.lock"]).unwrap().unwrap().file;
        assert_eq!(file, Some("Cargo.lock".into()));
    }

    #[test]
    fn explains_bad_options() {
        for bad in [
            &["--nodes"][..],
            &["--nodes", "x"],
            &["--links", "5000000000"],
            &["--what"],
            &["a.csv", "b.csv"],
        ] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }
}
