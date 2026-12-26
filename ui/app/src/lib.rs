//! SaveKnot's interface: games and settings in orbit, drawn with WebGL.
//!
//! Everything except `browser` also builds natively, where tests drive the
//! whole interface without a browser.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code, reason = "only the browser build has an entry point"))]

mod app;
#[cfg(test)]
mod app_tests;
mod bars;
mod camera;
mod command;
mod describe;
#[cfg(test)]
mod fake;
mod format;
mod forms;
mod icon;
mod library;
mod model;
mod orbit;
mod page;
mod paint;
mod platform;
mod store;
mod systems;
mod theme;
mod tree;
mod universe;

#[cfg(target_arch = "wasm32")]
mod browser;

#[cfg(target_arch = "wasm32")]
mod web {
    use eframe::egui;
    use wasm_bindgen::prelude::*;

    use crate::app::App;
    use crate::browser::Browser;

    struct Page {
        app: App,
        browser: Browser,
    }

    impl eframe::App for Page {
        fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
            self.app.ui(ui, &mut self.browser);
        }

        fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
            crate::theme::BACKGROUND.to_normalized_gamma_f32()
        }
    }

    /// Starts the interface on a canvas. Fails when WebGL is not available.
    #[wasm_bindgen]
    pub async fn start(canvas: web_sys::HtmlCanvasElement) -> Result<(), JsValue> {
        let runner = eframe::WebRunner::new();
        let options = eframe::WebOptions::default();
        let create: eframe::AppCreator<'static> = Box::new(|context| {
            let browser = Browser::new(context.egui_ctx.clone()).ok_or("The page has no window")?;
            let app = App::new(&context.egui_ctx, browser.address(), &browser);
            Ok(Box::new(Page { app, browser }))
        });
        runner.start(canvas, options, create).await
    }
}
