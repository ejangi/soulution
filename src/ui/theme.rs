use gpui::{Background, Hsla, WindowAppearance, linear_color_stop, linear_gradient, rgb, rgba};

/// Adaptive Light/Dark palette built around Soulution's original brand colors (`#0085FF` -> `#00B2FF`).
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub is_dark: bool,
    pub brand_primary: Hsla,
    pub brand_secondary: Hsla,
    pub brand_tint: Hsla,
    pub brand_border: Hsla,
    pub bg_app: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_surface: Hsla,
    pub bg_surface_hover: Hsla,
    pub bg_input: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub text_on_brand: Hsla,
    pub danger: Hsla,
    pub danger_tint: Hsla,
    pub success: Hsla,
    pub success_tint: Hsla,
    pub warning: Hsla,
    pub warning_tint: Hsla,
    pub selection: Hsla,
}

impl Theme {
    pub fn from_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }

    pub fn light() -> Self {
        Self {
            is_dark: false,
            brand_primary: rgb(0x0085FF).into(),
            brand_secondary: rgb(0x00B2FF).into(),
            brand_tint: rgb(0xEBF6FF).into(),
            brand_border: rgb(0x0085FF).into(),
            bg_app: rgb(0xFFFFFF).into(),
            bg_sidebar: rgb(0xF6F8FA).into(),
            bg_surface: rgb(0xFFFFFF).into(),
            bg_surface_hover: rgb(0xF0F4F8).into(),
            bg_input: rgb(0xFFFFFF).into(),
            border: rgb(0xE5E5E5).into(),
            border_strong: rgb(0xCBD3DA).into(),
            text_primary: rgb(0x2B3844).into(),
            text_secondary: rgb(0x455462).into(),
            text_muted: rgb(0x8896A4).into(),
            text_on_brand: rgb(0xFFFFFF).into(),
            danger: rgb(0xF44336).into(),
            danger_tint: rgb(0xFDECEC).into(),
            success: rgb(0x1E9E5A).into(),
            success_tint: rgb(0xE8F7EE).into(),
            warning: rgb(0xC97A00).into(),
            warning_tint: rgb(0xFFF6E5).into(),
            selection: rgba(0x0085FF33).into(),
        }
    }

    pub fn dark() -> Self {
        Self {
            is_dark: true,
            brand_primary: rgb(0x1A93FF).into(),
            brand_secondary: rgb(0x00B8FF).into(),
            brand_tint: rgba(0x0085FF2E).into(),
            brand_border: rgb(0x33A0FF).into(),
            bg_app: rgb(0x12161C).into(),
            bg_sidebar: rgb(0x171C24).into(),
            bg_surface: rgb(0x1D242F).into(),
            bg_surface_hover: rgb(0x242D3B).into(),
            bg_input: rgb(0x171D26).into(),
            border: rgb(0x2B3544).into(),
            border_strong: rgb(0x3D4A5E).into(),
            text_primary: rgb(0xEDF2F7).into(),
            text_secondary: rgb(0xB8C4D0).into(),
            text_muted: rgb(0x7D8C9D).into(),
            text_on_brand: rgb(0xFFFFFF).into(),
            danger: rgb(0xF2645A).into(),
            danger_tint: rgba(0xF4433626).into(),
            success: rgb(0x3CD07E).into(),
            success_tint: rgba(0x3CD07E22).into(),
            warning: rgb(0xF5B041).into(),
            warning_tint: rgba(0xF5B04124).into(),
            selection: rgba(0x33A0FF44).into(),
        }
    }

    pub fn brand_gradient(&self) -> Background {
        linear_gradient(
            135.0,
            linear_color_stop(rgb(0x0085FF), 0.0),
            linear_color_stop(rgb(0x00B2FF), 1.0),
        )
    }

    pub fn brand_button_gradient(&self) -> Background {
        linear_gradient(
            180.0,
            linear_color_stop(rgb(0x0085FF), 0.0),
            linear_color_stop(rgb(0x00B2FF), 1.0),
        )
    }
}
