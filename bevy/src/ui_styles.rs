//! Shared text styles and UI colours.

use bevy::prelude::*;

pub const FIRA_BOLD: &str = "fonts/FiraSans-Bold.ttf";
const FIRA_REGULAR: &str = "fonts/FiraSans-Regular.ttf";

pub const COLOR_TEXT_PRIMARY: Color = Color::srgb(0.95, 0.95, 0.95);
pub const COLOR_TEXT_SECONDARY: Color = Color::srgb(0.7, 0.7, 0.7);
pub const COLOR_GOLD: Color = Color::srgb(1.0, 0.82, 0.2);
pub const COLOR_LOSE: Color = Color::srgb(1.0, 0.25, 0.25);
pub const COLOR_WIN: Color = Color::srgb(0.0, 0.86, 0.31);
pub const COLOR_DRAW: Color = Color::srgb(0.9, 0.9, 0.4);

fn style(
    asset_server: &AssetServer,
    font: &'static str,
    size: f32,
    color: Color,
) -> (TextFont, TextColor) {
    (
        TextFont {
            font: asset_server.load(font).into(),
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

pub fn heading_style(asset_server: &AssetServer) -> (TextFont, TextColor) {
    style(asset_server, FIRA_BOLD, 48.0, COLOR_TEXT_PRIMARY)
}

pub fn subtitle_style(asset_server: &AssetServer) -> (TextFont, TextColor) {
    style(asset_server, FIRA_BOLD, 32.0, COLOR_TEXT_PRIMARY)
}

pub fn body_style(asset_server: &AssetServer) -> (TextFont, TextColor) {
    style(asset_server, FIRA_REGULAR, 24.0, COLOR_TEXT_PRIMARY)
}

pub fn caption_style(asset_server: &AssetServer) -> (TextFont, TextColor) {
    style(asset_server, FIRA_REGULAR, 16.0, COLOR_TEXT_SECONDARY)
}

pub fn text_style(asset_server: &AssetServer, size: f32, color: Color) -> (TextFont, TextColor) {
    style(asset_server, FIRA_BOLD, size, color)
}

/// Full-screen root that centres its children in a column.
pub fn screen_root(row_gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        row_gap: Val::Px(row_gap),
        ..default()
    }
}
