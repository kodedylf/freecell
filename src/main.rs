mod app;
mod art;
mod game;
mod solver;
mod store;

use eframe::egui::ViewportBuilder;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("FreeCell")
            .with_app_id("freecell")
            .with_inner_size([1280.0, 900.0])
            .with_min_inner_size([640.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "freecell",
        options,
        Box::new(|cc| {
            app::install_fonts(&cc.egui_ctx);
            Ok(Box::new(app::App::new(store::default_path())))
        }),
    )
}
