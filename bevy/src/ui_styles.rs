//! Shared UI helpers: text styles, colours, layout thresholds.

use bevy::prelude::*;

const FIRA_BOLD: &str = "fonts/FiraSans-Bold.ttf";
const GG_REGULAR: &str = "fonts/gg-sans-Regular.ttf";

pub const COLOR_TEXT_PRIMARY: Color = Color::srgb(0.95, 0.95, 0.95);
pub const COLOR_TEXT_SECONDARY: Color = Color::srgb(0.7, 0.7, 0.7);

/// Width/height ratio at which the menu switches from column to row layout.
pub const ASPECT_RATIO_THRESHOLD: f32 = 1.5;

// Bevy 0.18: `AssetServer::load` requires `Into<AssetPath<'static>>`;
// take `&'static str` so the path lifetime survives the call.
fn style(
    asset_server: &AssetServer,
    font: &'static str,
    size: f32,
    color: Color,
) -> (TextFont, TextColor) {
    (
        TextFont {
            font: asset_server.load(font),
            font_size: size,
            ..default()
        },
        TextColor(color),
    )
}

pub fn heading_style(asset_server: &Res<AssetServer>) -> (TextFont, TextColor) {
    style(asset_server, FIRA_BOLD, 48.0, COLOR_TEXT_PRIMARY)
}

pub fn subtitle_style(asset_server: &Res<AssetServer>) -> (TextFont, TextColor) {
    style(asset_server, FIRA_BOLD, 32.0, COLOR_TEXT_PRIMARY)
}

pub fn body_style(asset_server: &Res<AssetServer>) -> (TextFont, TextColor) {
    style(asset_server, GG_REGULAR, 24.0, COLOR_TEXT_PRIMARY)
}

pub fn caption_style(asset_server: &Res<AssetServer>) -> (TextFont, TextColor) {
    style(asset_server, GG_REGULAR, 16.0, COLOR_TEXT_SECONDARY)
}
