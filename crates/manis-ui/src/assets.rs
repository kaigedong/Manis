use std::borrow::Cow;
use std::sync::OnceLock;

use gpui::{AssetSource, Result, SharedString};

pub(crate) const BRAND_MARK_PATH: &str = "brand/manis-mark.svg";

pub(crate) const BRAND_MARK: &[u8] = include_bytes!("../../../assets/brand/manis-mark.svg");
#[cfg(any(target_os = "macos", test))]
pub(crate) const TRAY_TEMPLATE: &[u8] =
    include_bytes!("../../../assets/brand/manis-tray-template.svg");

/// Serves `BRAND_MARK` with explicit `width="64" height="64"` attributes so GPUI's `img()` SVG
/// rasterizer (which multiplies intrinsic dimensions by `SMOOTH_SVG_SCALE_FACTOR = 2.0`) decodes
/// a crisp 128×128 texture (~64 KiB) instead of a 2508×2508 texture (~24 MiB CPU + ~25.5 MiB GPU).
fn brand_mark_ui_svg() -> &'static [u8] {
    static NORMALIZED: OnceLock<Vec<u8>> = OnceLock::new();
    NORMALIZED
        .get_or_init(|| {
            const TARGET: &str = r#"<svg version="1.1" viewBox="0 0 1254 1254""#;
            const REPLACEMENT: &str =
                r#"<svg version="1.1" width="64" height="64" viewBox="0 0 1254 1254""#;
            if let Ok(svg) = std::str::from_utf8(BRAND_MARK)
                && svg.contains(TARGET)
            {
                return svg.replacen(TARGET, REPLACEMENT, 1).into_bytes();
            }
            BRAND_MARK.to_vec()
        })
        .as_slice()
}

/// Serves Manis-owned assets alongside the icons bundled by gpui-component.
pub struct Assets;

// The default component bundle omits the full catalog. Embed these extra Lucide icons.
gpui_component_assets::icon_assets!(
    ExtraIcons,
    [GripVertical, LayoutList, Network, Pin, Workflow, Zap]
);

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == BRAND_MARK_PATH {
            return Ok(Some(Cow::Borrowed(brand_mark_ui_svg())));
        }
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_component_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut assets = gpui_component_assets::Assets.list(path)?;
        assets.extend(ExtraIcons.list(path)?);
        if BRAND_MARK_PATH.starts_with(path) {
            assets.push(BRAND_MARK_PATH.into());
        }
        Ok(assets)
    }
}

#[cfg(test)]
mod tests {
    use gpui::AssetSource as _;

    use super::{Assets, BRAND_MARK_PATH, TRAY_TEMPLATE};

    #[test]
    fn rule_drag_handle_is_embedded_alongside_the_component_icons() {
        for icon in [
            gpui_component_assets::IconName::GripVertical,
            gpui_component_assets::IconName::LayoutList,
            gpui_component_assets::IconName::Network,
            gpui_component_assets::IconName::Pin,
            gpui_component_assets::IconName::Workflow,
            gpui_component_assets::IconName::Zap,
        ] {
            let path = icon.path();
            assert!(Assets.load(&path).unwrap().is_some(), "missing {path}");
            assert!(
                Assets.list("icons/").unwrap().contains(&path),
                "unlisted {path}"
            );
        }
    }

    fn assert_safe_embedded_svg(bytes: &[u8]) {
        let svg = std::str::from_utf8(bytes).expect("brand asset is UTF-8 SVG");

        assert!(svg.contains("<svg"));
        assert!(!svg.contains("<script"));
        assert!(!svg.contains("<foreignObject"));
        assert!(!svg.contains("href=\"http://") && !svg.contains("href=\"https://"));
    }

    #[test]
    fn brand_mark_is_embedded_without_remote_or_executable_content() {
        let bytes = Assets
            .load(BRAND_MARK_PATH)
            .expect("load embedded brand mark")
            .expect("brand mark exists");
        assert_safe_embedded_svg(&bytes);
        assert_safe_embedded_svg(TRAY_TEMPLATE);
        let svg = std::str::from_utf8(&bytes).expect("brand mark UTF-8");
        assert!(
            svg.contains(r#"width="64" height="64""#),
            "UI brand mark SVG must declare explicit small dimensions to avoid multi-megapixel rasterization"
        );
    }
}
