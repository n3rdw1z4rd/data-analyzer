//! data-analyzer: explore large networks and tables of data in 3D.
//!
//! The window and its tools are in `da_app`. What only this app has goes here.

use da_app::{About, Product};

struct DataAnalyzer;

impl Product for DataAnalyzer {
    fn about(&self) -> &'static About {
        &About {
            name: "data-analyzer",
            summary: "explore large networks and tables of data in 3D",
            tables: true,
            code: None,
        }
    }
}

fn main() -> eframe::Result {
    da_app::run(Box::new(DataAnalyzer))
}
