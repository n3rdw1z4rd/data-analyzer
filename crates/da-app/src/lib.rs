//! The window that the apps share: the 3D view, the table, the node graph, the
//! analyses, versions, pins and project files.
//!
//! An app is a [`Product`]: it says what it can open, and may add a tool of its own.
//! [`run`] does the rest.

mod app;
mod bench;
mod colour;
mod columns;
mod comparison;
mod dataset;
mod dependencies;
mod detail;
mod groups;
mod jobs;
mod key_nodes;
mod oddities;
mod pins;
mod product;
mod recent;
mod rescue;
mod table;
mod timeline;
mod versions;

use std::path::PathBuf;
use std::sync::Arc;

use da_core::generate::Planted;
use da_render::NetworkRenderer;
use eframe::{egui, egui_wgpu, wgpu};

pub use app::App;
pub use app::panel::{list, tall_list};
pub use app::rule::with_commas;
pub use dataset::Dataset;
pub use product::{About, Code, Extra, Opened, Product, View};

/// What `--help` says.
fn help(about: &About) -> String {
    let name = about.name;
    let mut text = format!(
        "{name}: {}\n\nUsage: {name} [options] [files]\n\n",
        about.summary
    );
    text += if about.code.is_some() {
        "\
A folder is opened as a repository (Git, Mercurial, Subversion or CVS), with its files
as nodes. A file is a saved .network or a Cargo.lock. Several Cargo.lock files are
opened as versions of one network.

"
    } else {
        "\
A file is a saved .network, a Cargo.lock, or a .csv or .tsv table. Several are opened
as versions of one network. Without any, a sample network is generated:

"
    };
    if about.tables {
        text += "\
  --nodes N         nodes to generate (default 100000)
  --links N         links to generate (default 500000)
  --communities N   planted communities (default 40)
  --seed N          random seed (default 1)
";
    }
    text + "\
  --bench           measure drawing speed (about a minute), print it and quit
"
}

/// What the command line asked for.
struct Args {
    files: Vec<PathBuf>,
    planted: Planted,
    bench: bool,
}

/// `Ok(None)` means help was asked for.
fn parse(mut args: impl Iterator<Item = String>, about: &About) -> Result<Option<Args>, String> {
    let mut out = Args {
        files: Vec::new(),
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
            "--nodes" | "--links" | "--communities" | "--seed" if !about.tables => {
                return Err(format!("{name} is for data-analyzer"));
            }
            "--nodes" => out.planted.nodes = small(number()?)?,
            "--links" => out.planted.links = small(number()?)?,
            "--communities" => out.planted.communities = small(number()?)?,
            "--seed" => out.planted.seed = number()?,
            "--bench" => out.bench = true,
            "--help" | "-h" => return Ok(None),
            _ if name.starts_with('-') => return Err(format!("unknown option {name:?}")),
            _ => out.files.push(name.into()),
        }
    }
    if out.bench && out.files.is_empty() && !about.tables {
        return Err("--bench needs something to open".into());
    }
    Ok(Some(out))
}

/// Open the window of an app, and stay until it's closed.
pub fn run(product: Box<dyn Product>) -> eframe::Result {
    let about = product.about();
    let args = match parse(std::env::args().skip(1), about) {
        Ok(Some(args)) => args,
        Ok(None) => {
            print!("{}", help(about));
            return Ok(());
        }
        Err(e) => {
            eprintln!("{e}\n\n{}", help(about));
            std::process::exit(2);
        }
    };

    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    // No OpenGL: it lacks the storage buffers the renderer needs.
    setup.instance_descriptor.backends =
        wgpu::Backends::from_env().unwrap_or(wgpu::Backends::PRIMARY);
    setup.device_descriptor = Arc::new(|adapter| wgpu::DeviceDescriptor {
        label: Some(about.name),
        required_features: adapter.features() & NetworkRenderer::OPTIONAL_FEATURES,
        ..Default::default()
    });
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(about.name)
            .with_inner_size([1440.0, 900.0]),
        wgpu_options: egui_wgpu::WgpuConfiguration {
            wgpu_setup: setup.into(),
            ..Default::default()
        },
        ..Default::default()
    };
    eframe::run_native(
        about.name,
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::App::new(
                cc,
                product,
                args.files,
                args.planted,
                args.bench,
            )?))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLES: About = About {
        name: "data-analyzer",
        summary: "",
        tables: true,
        code: None,
    };

    fn run(args: &[&str]) -> Result<Option<Args>, String> {
        parse(args.iter().map(|s| s.to_string()), &TABLES)
    }

    #[test]
    fn reads_options() {
        let a = run(&["--nodes", "1_000", "--bench", "--seed", "7"])
            .unwrap()
            .unwrap();
        assert_eq!((a.planted.nodes, a.planted.seed, a.bench), (1000, 7, true));
        assert!(run(&["-h"]).unwrap().is_none());
        let files = run(&["1.csv", "2.csv"]).unwrap().unwrap().files;
        assert_eq!(files, ["1.csv", "2.csv"].map(PathBuf::from));
    }

    #[test]
    fn without_tables_there_are_no_samples() {
        let about = About {
            tables: false,
            ..TABLES
        };
        let run = |args: &[&str]| parse(args.iter().map(|s| s.to_string()), &about);
        assert!(run(&["--nodes", "5"]).is_err());
        assert!(run(&["--bench"]).is_err());
        assert!(run(&["--bench", "code"]).is_ok());
        assert!(!help(&about).contains("--nodes") && help(&TABLES).contains("--nodes"));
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
