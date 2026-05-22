#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color(pub f32, pub f32, pub f32, pub f32);

impl Color {
    pub const fn srgb(r: f32, g: f32, b: f32) -> Self {
        Self(r, g, b, 1.0)
    }
    pub const fn srgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self(r, g, b, a)
    }
}
