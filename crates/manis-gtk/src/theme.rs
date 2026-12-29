//! Cohesive GTK4/Libadwaita theme engine supporting Carbon Studio (Dark), Porcelain Paper (Light),
//! Desktop System sync, and live Omarchy (`colors.toml`) integration, plus SVG brand mark rendering.

use std::cell::RefCell;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use manis_profile::write_private_atomic;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Resolvers, Tree};
use serde::{Deserialize, Serialize};

use crate::model::{ThemePreference, is_tiling_wayland_session, parse_omarchy_colors_toml};

const STYLE_CSS: &str = include_str!("style.css");
const BRAND_MARK_SVG: &[u8] = include_bytes!("../../../assets/brand/manis-mark.svg");
const UI_STATE_FILE: &str = "ui-state.json";

thread_local! {
    static DYNAMIC_PALETTE_PROVIDER: RefCell<Option<gtk4::CssProvider>> = const { RefCell::new(None) };
    static ACTIVE_CAIRO_COLORS: RefCell<CairoPalette> = const { RefCell::new(CairoPalette::CARBON_DARK) };
}

/// RGB strokes/fills exposed to Cairo sparkline, traffic bar, and topology Bézier renderers so
/// canvas visuals stay 100% harmonized with the active theme (Carbon Dark, Porcelain Light, or Omarchy).
#[derive(Clone, Copy, Debug)]
pub struct CairoPalette {
    pub download: (f64, f64, f64),
    pub upload: (f64, f64, f64),
    pub card_bg: (f64, f64, f64),
    pub border_strong: (f64, f64, f64),
    pub text_primary: (f64, f64, f64),
    pub accent: (f64, f64, f64),
    pub route: (f64, f64, f64),
    pub ok: (f64, f64, f64),
    pub err: (f64, f64, f64),
}

impl CairoPalette {
    const CARBON_DARK: Self = Self {
        download: (0.376, 0.647, 0.980),      // #60A5FA
        upload: (0.204, 0.827, 0.600),        // #34D399
        card_bg: (0.125, 0.137, 0.165),       // #20232A
        border_strong: (0.580, 0.620, 0.680), // neutral slate
        text_primary: (0.953, 0.957, 0.965),  // #F3F4F6
        accent: (0.231, 0.510, 0.965),        // #3B82F6
        route: (0.220, 0.741, 0.973),         // #38BDF8
        ok: (0.204, 0.827, 0.600),            // #34D399
        err: (0.973, 0.443, 0.443),           // #F87171
    };

    const PORCELAIN_LIGHT: Self = Self {
        download: (0.145, 0.388, 0.922),      // #2563EB
        upload: (0.016, 0.471, 0.341),        // #047857
        card_bg: (1.000, 1.000, 1.000),       // #FFFFFF
        border_strong: (0.380, 0.430, 0.510), // cool slate
        text_primary: (0.067, 0.094, 0.153),  // #111827
        accent: (0.145, 0.388, 0.922),        // #2563EB
        route: (0.008, 0.518, 0.780),         // #0284C7
        ok: (0.016, 0.471, 0.341),            // #047857
        err: (0.863, 0.149, 0.149),           // #DC2626
    };
}

/// Returns the active Cairo chart colors matching the currently loaded GTK theme.
#[must_use]
pub fn active_cairo_palette() -> CairoPalette {
    ACTIVE_CAIRO_COLORS.with(|cell| *cell.borrow())
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct UiStateFile {
    theme: ThemePreference,
}

/// Loads the persisted per-device theme preference from `store_dir/cache/ui-state.json`.
#[must_use]
pub fn load_theme_preference(store_dir: &Path) -> ThemePreference {
    if let Ok(env_theme) = env::var("MANIS_LOOK_THEME")
        && let Some(pref) = ThemePreference::from_key(&env_theme)
    {
        return pref;
    }
    let path = manis_service::brand::data_subdir_for_config(store_dir, "cache").join(UI_STATE_FILE);
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<UiStateFile>(&raw).ok())
        .map_or(ThemePreference::System, |state| state.theme)
}

/// Saves the per-device theme preference atomically into `store_dir/cache/ui-state.json`.
pub fn save_theme_preference(store_dir: &Path, pref: ThemePreference) {
    let cache_dir = manis_service::brand::data_subdir_for_config(store_dir, "cache");
    if let Ok(encoded) = serde_json::to_vec_pretty(&UiStateFile { theme: pref }) {
        let _ = write_private_atomic(&cache_dir, UI_STATE_FILE, &encoded);
    }
}

/// Installs the structural Manis CSS and dynamic palette provider onto the default GDK display.
pub fn install_css() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let structural = gtk4::CssProvider::new();
    structural.load_from_string(STYLE_CSS);
    gtk4::style_context_add_provider_for_display(
        &display,
        &structural,
        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let dynamic = gtk4::CssProvider::new();
    gtk4::style_context_add_provider_for_display(
        &display,
        &dynamic,
        gtk4::STYLE_PROVIDER_PRIORITY_USER,
    );
    DYNAMIC_PALETTE_PROVIDER.with(|slot| {
        *slot.borrow_mut() = Some(dynamic);
    });
}

/// Applies the selected theme preference to `AdwStyleManager`, injects cohesive Libadwaita
/// `@define-color` tokens, and updates tiling-WM classes on `window`.
pub fn apply_theme(window: &adw::ApplicationWindow, pref: ThemePreference) {
    let manager = adw::StyleManager::default();
    let omarchy = matches!(pref, ThemePreference::Omarchy | ThemePreference::System)
        .then(load_omarchy_theme_tokens)
        .flatten();

    let (scheme, is_dark) = match (pref, &omarchy) {
        (ThemePreference::Light, _) => (adw::ColorScheme::ForceLight, false),
        (ThemePreference::Dark, _) | (ThemePreference::Omarchy, None) => {
            (adw::ColorScheme::ForceDark, true)
        }
        (ThemePreference::Omarchy | ThemePreference::System, Some(o)) => (
            if o.is_dark {
                adw::ColorScheme::ForceDark
            } else {
                adw::ColorScheme::ForceLight
            },
            o.is_dark,
        ),
        (ThemePreference::System, None) => {
            manager.set_color_scheme(adw::ColorScheme::Default);
            (adw::ColorScheme::Default, manager.is_dark())
        }
    };
    manager.set_color_scheme(scheme);

    let (palette_css, cairo_palette) = if let Some(o) = omarchy {
        (o.css, o.cairo)
    } else if is_dark {
        (carbon_dark_css(), CairoPalette::CARBON_DARK)
    } else {
        (porcelain_light_css(), CairoPalette::PORCELAIN_LIGHT)
    };

    DYNAMIC_PALETTE_PROVIDER.with(|slot| {
        if let Some(provider) = slot.borrow().as_ref() {
            provider.load_from_string(&palette_css);
        }
    });
    ACTIVE_CAIRO_COLORS.with(|slot| {
        *slot.borrow_mut() = cairo_palette;
    });

    sync_window_theme_classes(window, is_dark);
    window.queue_draw();
}

/// Synchronizes `.manis-dark` / `.manis-light` and `.tiling-wm` classes on `window`.
pub fn sync_window_theme_classes(window: &adw::ApplicationWindow, is_dark: bool) {
    if is_dark {
        window.remove_css_class("manis-light");
        window.add_css_class("manis-dark");
    } else {
        window.remove_css_class("manis-dark");
        window.add_css_class("manis-light");
    }
    if is_tiling_wayland_session() {
        window.add_css_class("tiling-wm");
    }
}

struct PaletteTokens<'a> {
    sidebar: &'a str,
    canvas: &'a str,
    card: &'a str,
    subtle: &'a str,
    chip_bg: &'a str,
    btn_bg: &'a str,
    hover: &'a str,
    seg_track: &'a str,
    seg_active: &'a str,
    nav_selected: &'a str,
    border: &'a str,
    border_strong: &'a str,
    text_primary: &'a str,
    text_secondary: &'a str,
    text_tertiary: &'a str,
    accent: &'a str,
    accent_fg: &'a str,
    accent_text: &'a str,
    accent_soft: &'a str,
    route: &'a str,
    route_soft: &'a str,
    ok: &'a str,
    ok_soft: &'a str,
    ok_border: &'a str,
    warn: &'a str,
    warn_soft: &'a str,
    err: &'a str,
    err_soft: &'a str,
    err_border: &'a str,
}

fn render_palette_css(p: &PaletteTokens<'_>) -> String {
    format!(
        r"@define-color window_bg_color {canvas};
@define-color window_fg_color {text_primary};
@define-color view_bg_color {canvas};
@define-color view_fg_color {text_primary};
@define-color headerbar_bg_color {canvas};
@define-color headerbar_fg_color {text_primary};
@define-color headerbar_backdrop_color {canvas};
@define-color headerbar_border_color transparent;
@define-color sidebar_bg_color {sidebar};
@define-color sidebar_fg_color {text_primary};
@define-color sidebar_backdrop_color {sidebar};
@define-color card_bg_color {card};
@define-color card_fg_color {text_primary};
@define-color dialog_bg_color {card};
@define-color dialog_fg_color {text_primary};
@define-color popover_bg_color {card};
@define-color popover_fg_color {text_primary};
@define-color accent_bg_color {accent};
@define-color accent_fg_color {accent_fg};
@define-color accent_color {accent_text};

@define-color manis_sidebar {sidebar};
@define-color manis_canvas {canvas};
@define-color manis_card {card};
@define-color manis_subtle {subtle};
@define-color manis_chip_bg {chip_bg};
@define-color manis_btn_bg {btn_bg};
@define-color manis_hover {hover};
@define-color manis_seg_track {seg_track};
@define-color manis_seg_active {seg_active};
@define-color manis_nav_selected {nav_selected};
@define-color manis_border {border};
@define-color manis_border_strong {border_strong};
@define-color manis_text_primary {text_primary};
@define-color manis_text_secondary {text_secondary};
@define-color manis_text_tertiary {text_tertiary};
@define-color manis_accent {accent};
@define-color manis_accent_fg {accent_fg};
@define-color manis_accent_text {accent_text};
@define-color manis_accent_soft {accent_soft};
@define-color manis_route {route};
@define-color manis_route_soft {route_soft};
@define-color manis_ok {ok};
@define-color manis_ok_soft {ok_soft};
@define-color manis_ok_border {ok_border};
@define-color manis_warn {warn};
@define-color manis_warn_soft {warn_soft};
@define-color manis_err {err};
@define-color manis_err_soft {err_soft};
@define-color manis_err_border {err_border};
",
        sidebar = p.sidebar,
        canvas = p.canvas,
        card = p.card,
        subtle = p.subtle,
        chip_bg = p.chip_bg,
        btn_bg = p.btn_bg,
        hover = p.hover,
        seg_track = p.seg_track,
        seg_active = p.seg_active,
        nav_selected = p.nav_selected,
        border = p.border,
        border_strong = p.border_strong,
        text_primary = p.text_primary,
        text_secondary = p.text_secondary,
        text_tertiary = p.text_tertiary,
        accent = p.accent,
        accent_fg = p.accent_fg,
        accent_text = p.accent_text,
        accent_soft = p.accent_soft,
        route = p.route,
        route_soft = p.route_soft,
        ok = p.ok,
        ok_soft = p.ok_soft,
        ok_border = p.ok_border,
        warn = p.warn,
        warn_soft = p.warn_soft,
        err = p.err,
        err_soft = p.err_soft,
        err_border = p.err_border,
    )
}

fn carbon_dark_css() -> String {
    render_palette_css(&PaletteTokens {
        sidebar: "#131518",
        canvas: "#181A1F",
        card: "#20232A",
        subtle: "#15171C",
        chip_bg: "rgba(255, 255, 255, 0.06)",
        btn_bg: "#2A2F3A",
        hover: "#272B34",
        seg_track: "#121418",
        seg_active: "#2E3440",
        nav_selected: "#232730",
        border: "rgba(255, 255, 255, 0.08)",
        border_strong: "rgba(255, 255, 255, 0.16)",
        text_primary: "#F3F4F6",
        text_secondary: "#9CA3AF",
        text_tertiary: "#6B7280",
        accent: "#2563EB",
        accent_fg: "#FFFFFF",
        accent_text: "#60A5FA",
        accent_soft: "rgba(59, 130, 246, 0.16)",
        route: "#38BDF8",
        route_soft: "rgba(56, 189, 248, 0.14)",
        ok: "#34D399",
        ok_soft: "rgba(52, 211, 153, 0.14)",
        ok_border: "rgba(52, 211, 153, 0.35)",
        warn: "#FBBF24",
        warn_soft: "rgba(251, 191, 36, 0.15)",
        err: "#F87171",
        err_soft: "rgba(248, 113, 113, 0.15)",
        err_border: "rgba(248, 113, 113, 0.32)",
    })
}

fn porcelain_light_css() -> String {
    render_palette_css(&PaletteTokens {
        sidebar: "#EEF0F4",
        canvas: "#F6F7F9",
        card: "#FFFFFF",
        subtle: "#EFF1F5",
        chip_bg: "rgba(15, 23, 42, 0.06)",
        btn_bg: "#F1F3F7",
        hover: "#E8EBF1",
        seg_track: "#E5E8EE",
        seg_active: "#FFFFFF",
        nav_selected: "#FFFFFF",
        border: "rgba(15, 23, 42, 0.09)",
        border_strong: "rgba(15, 23, 42, 0.18)",
        text_primary: "#111827",
        text_secondary: "#4B5563",
        text_tertiary: "#6B7280",
        accent: "#2563EB",
        accent_fg: "#FFFFFF",
        accent_text: "#1D4ED8",
        accent_soft: "rgba(37, 99, 235, 0.10)",
        route: "#0284C7",
        route_soft: "rgba(2, 132, 199, 0.11)",
        ok: "#047857",
        ok_soft: "rgba(4, 120, 87, 0.11)",
        ok_border: "rgba(4, 120, 87, 0.32)",
        warn: "#B45309",
        warn_soft: "rgba(180, 83, 9, 0.12)",
        err: "#DC2626",
        err_soft: "rgba(220, 38, 38, 0.11)",
        err_border: "rgba(220, 38, 38, 0.28)",
    })
}

struct OmarchyResolvedTheme {
    is_dark: bool,
    css: String,
    cairo: CairoPalette,
}

#[allow(clippy::too_many_lines)]
fn load_omarchy_theme_tokens() -> Option<OmarchyResolvedTheme> {
    let home = env::var_os("HOME")?;
    let path = PathBuf::from(home).join(".local/state/omarchy/current/theme/colors.toml");
    let content = fs::read_to_string(path).ok()?;
    let colors = parse_omarchy_colors_toml(&content);
    let bg = colors.get("background")?.as_str();
    let fg = colors.get("foreground")?.as_str();
    let accent = colors.get("accent").map_or("#3B82F6", String::as_str);

    let is_dark = colors
        .get("mode")
        .map_or_else(|| hex_luminance(bg) < 0.45, |m| m != "light");

    let sidebar = colors
        .get("dark_background")
        .or_else(|| colors.get("darker_background"))
        .map_or(bg, String::as_str);
    let card = colors.get("lighter_background").map_or(bg, String::as_str);
    let subtle = colors
        .get("darker_background")
        .map_or(sidebar, String::as_str);
    let hover = colors.get("selection").map_or(card, String::as_str);
    let text_sec = colors
        .get("light_foreground")
        .or_else(|| colors.get("muted"))
        .map_or(fg, String::as_str);
    let text_ter = colors.get("muted").map_or(text_sec, String::as_str);
    let ok = colors.get("green").map_or("#34D399", String::as_str);
    let warn = colors.get("yellow").map_or("#FBBF24", String::as_str);
    let err = colors.get("red").map_or("#F87171", String::as_str);
    let route = colors.get("cyan").map_or(accent, String::as_str);

    let accent_fg = if hex_luminance(accent) > 0.42 {
        "#111111"
    } else {
        "#FFFFFF"
    };
    let chip_bg = if is_dark {
        "rgba(255, 255, 255, 0.06)"
    } else {
        "rgba(15, 23, 42, 0.06)"
    };
    let border = if is_dark {
        "rgba(255, 255, 255, 0.09)"
    } else {
        "rgba(15, 23, 42, 0.10)"
    };
    let border_strong = if is_dark {
        "rgba(255, 255, 255, 0.18)"
    } else {
        "rgba(15, 23, 42, 0.20)"
    };

    let accent_soft = hex_rgba(accent, 0.16);
    let route_soft = hex_rgba(route, 0.15);
    let ok_soft = hex_rgba(ok, 0.15);
    let ok_border = hex_rgba(ok, 0.36);
    let warn_soft = hex_rgba(warn, 0.15);
    let err_soft = hex_rgba(err, 0.15);
    let err_border = hex_rgba(err, 0.32);

    let css = render_palette_css(&PaletteTokens {
        sidebar,
        canvas: bg,
        card,
        subtle,
        chip_bg,
        btn_bg: hover,
        hover,
        seg_track: subtle,
        seg_active: hover,
        nav_selected: card,
        border,
        border_strong,
        text_primary: fg,
        text_secondary: text_sec,
        text_tertiary: text_ter,
        accent,
        accent_fg,
        accent_text: accent,
        accent_soft: &accent_soft,
        route,
        route_soft: &route_soft,
        ok,
        ok_soft: &ok_soft,
        ok_border: &ok_border,
        warn,
        warn_soft: &warn_soft,
        err,
        err_soft: &err_soft,
        err_border: &err_border,
    });

    let fallback = if is_dark {
        CairoPalette::CARBON_DARK
    } else {
        CairoPalette::PORCELAIN_LIGHT
    };
    let cairo = CairoPalette {
        download: parse_hex_rgb_f64(accent).unwrap_or(fallback.download),
        upload: parse_hex_rgb_f64(ok).unwrap_or(fallback.upload),
        card_bg: parse_hex_rgb_f64(card).unwrap_or(fallback.card_bg),
        border_strong: parse_hex_rgb_f64(text_ter).unwrap_or(fallback.border_strong),
        text_primary: parse_hex_rgb_f64(fg).unwrap_or(fallback.text_primary),
        accent: parse_hex_rgb_f64(accent).unwrap_or(fallback.accent),
        route: parse_hex_rgb_f64(route).unwrap_or(fallback.route),
        ok: parse_hex_rgb_f64(ok).unwrap_or(fallback.ok),
        err: parse_hex_rgb_f64(err).unwrap_or(fallback.err),
    };
    Some(OmarchyResolvedTheme {
        is_dark,
        css,
        cairo,
    })
}

fn parse_hex_rgb_f64(hex: &str) -> Option<(f64, f64, f64)> {
    let digits = hex.trim().strip_prefix('#')?;
    if digits.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&digits[0..2], 16).ok()?;
    let g = u8::from_str_radix(&digits[2..4], 16).ok()?;
    let b = u8::from_str_radix(&digits[4..6], 16).ok()?;
    Some((
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
    ))
}

fn hex_rgba(hex: &str, alpha: f64) -> String {
    let digits = hex.trim().strip_prefix('#').unwrap_or("3B82F6");
    if digits.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&digits[0..2], 16),
            u8::from_str_radix(&digits[2..4], 16),
            u8::from_str_radix(&digits[4..6], 16),
        )
    {
        return format!("rgba({r}, {g}, {b}, {alpha:.2})");
    }
    format!("rgba(59, 130, 246, {alpha:.2})")
}

fn hex_luminance(hex: &str) -> f64 {
    let Some((r, g, b)) = parse_hex_rgb_f64(hex) else {
        return 0.0;
    };
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Rasterizes the official Manis brand mark SVG into a `gdk::MemoryTexture` for sidebar branding.
#[must_use]
pub fn brand_mark_texture(size_px: u32) -> Option<gdk::MemoryTexture> {
    let tree = Tree::from_data(BRAND_MARK_SVG, &Options::default(), &Resolvers::default()).ok()?;
    let mut pixmap = Pixmap::new(size_px, size_px)?;
    let svg_size = tree.size();
    #[allow(clippy::cast_precision_loss)]
    let target = size_px as f32;
    let sx = target / svg_size.width().max(1.0);
    let sy = target / svg_size.height().max(1.0);
    resvg::render(&tree, Transform::from_scale(sx, sy), &mut pixmap.as_mut());

    // Convert premultiplied RGBA to unpremultiplied RGBA bytes for GDK R8g8b8a8.
    let mut rgba = Vec::with_capacity(pixmap.data().len());
    for pixel in pixmap.pixels() {
        let c = pixel.demultiply();
        rgba.push(c.red());
        rgba.push(c.green());
        rgba.push(c.blue());
        rgba.push(c.alpha());
    }
    let bytes = glib::Bytes::from_owned(rgba);
    let stride = usize::try_from(size_px).ok()?.checked_mul(4)?;
    let width = i32::try_from(size_px).ok()?;
    let height = i32::try_from(size_px).ok()?;
    Some(gdk::MemoryTexture::new(
        width,
        height,
        gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        stride,
    ))
}
