//! Phosphor icons as an egui font fallback (toolbar, sidebar, PTZ chrome).

use eframe::egui;

pub use egui_phosphor::regular::*;

const INTER_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "inter".into(),
        egui::FontData::from_static(INTER_REGULAR).into(),
    );
    fonts.font_data.insert(
        "inter-semibold".into(),
        egui::FontData::from_static(INTER_SEMIBOLD).into(),
    );
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        family.insert(0, "inter".into());
    }
    fonts.families.insert(
        egui::FontFamily::Name("semibold".into()),
        vec!["inter-semibold".into(), "inter".into()],
    );
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    if let Some(family) = fonts
        .families
        .get_mut(&egui::FontFamily::Name("semibold".into()))
    {
        if !family.iter().any(|k| k == "phosphor") {
            family.push("phosphor".into());
        }
    }
    ctx.set_fonts(fonts);
}

pub fn labeled(icon: &str, text: &str) -> String {
    format!("{icon}  {text}")
}
