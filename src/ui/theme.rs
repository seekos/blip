//! 桌面端主题与品牌色板：统一浅色 / 深色 / 跟随系统模式，并对齐 Blip 的 Slate + Blue 视觉体系。

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

use crate::session::store::ThemePreference;

/// 按用户偏好的外观模式应用 Blip 主题与 Slate + Blue 品牌色板。
pub fn apply_theme(preference: ThemePreference, window: Option<&mut Window>, cx: &mut App) {
    let mode = match preference {
        ThemePreference::System => window
            .as_ref()
            .map(|window| window.appearance())
            .unwrap_or_else(|| cx.window_appearance())
            .into(),
        ThemePreference::Light => ThemeMode::Light,
        ThemePreference::Dark => ThemeMode::Dark,
    };

    Theme::change(mode, window, cx);

    Theme::update(cx, |theme| {
        theme.radius = px(8.);
        theme.radius_lg = px(12.);

        if theme.is_dark() {
            let primary: Hsla = rgb(0x3b82f6).into();
            let primary_hover: Hsla = rgb(0x60a5fa).into();
            let primary_active: Hsla = rgb(0x2563eb).into();
            let primary_fg: Hsla = rgb(0xffffff).into();

            theme.colors.primary = primary;
            theme.colors.primary_hover = primary_hover;
            theme.colors.primary_active = primary_active;
            theme.colors.primary_foreground = primary_fg;
            theme.colors.button_primary = primary;
            theme.colors.button_primary_hover = primary_hover;
            theme.colors.button_primary_active = primary_active;
            theme.colors.button_primary_foreground = primary_fg;
            theme.colors.ring = primary_hover;
            theme.colors.progress_bar = primary_hover;
            theme.colors.link = primary_hover;
            theme.colors.link_hover = rgb(0x93c5fd).into();
            theme.colors.link_active = primary;

            theme.colors.background = rgb(0x0f172a).into();
            theme.colors.foreground = rgb(0xf8fafc).into();
            theme.colors.secondary = rgb(0x1e293b).into();
            theme.colors.secondary_hover = rgb(0x334155).into();
            theme.colors.secondary_active = rgb(0x475569).into();
            theme.colors.secondary_foreground = rgb(0xf1f5f9).into();
            theme.colors.muted = rgb(0x1e293b).into();
            theme.colors.muted_foreground = rgb(0x94a3b8).into();
            theme.colors.accent = rgb(0x1e293b).into();
            theme.colors.accent_foreground = rgb(0xf8fafc).into();
            theme.colors.border = rgb(0x334155).into();
            theme.colors.input = rgb(0x334155).into();
            theme.colors.popover = rgb(0x111827).into();
            theme.colors.popover_foreground = rgb(0xf8fafc).into();
            theme.colors.title_bar = rgb(0x0b1120).into();
            theme.colors.title_bar_border = rgb(0x1e293b).into();
            theme.colors.status_bar = rgb(0x0b1120).into();
            theme.colors.status_bar_border = rgb(0x1e293b).into();
            theme.colors.table = rgb(0x0f172a).into();
            theme.colors.table_head = rgb(0x111827).into();
            theme.colors.table_head_foreground = rgb(0x94a3b8).into();
            theme.colors.table_even = rgb(0x131d33).into();
            theme.colors.table_hover = rgb(0x1e293b).into();
            theme.colors.table_row_border = rgb(0x1e293b).into();
            theme.colors.table_active = hsla(217. / 360., 0.91, 0.60, 0.18);
            theme.colors.table_active_border = primary_hover;
        } else {
            let primary: Hsla = rgb(0x2563eb).into();
            let primary_hover: Hsla = rgb(0x1d4ed8).into();
            let primary_active: Hsla = rgb(0x1e40af).into();
            let primary_fg: Hsla = rgb(0xffffff).into();

            theme.colors.primary = primary;
            theme.colors.primary_hover = primary_hover;
            theme.colors.primary_active = primary_active;
            theme.colors.primary_foreground = primary_fg;
            theme.colors.button_primary = primary;
            theme.colors.button_primary_hover = primary_hover;
            theme.colors.button_primary_active = primary_active;
            theme.colors.button_primary_foreground = primary_fg;
            theme.colors.ring = primary;
            theme.colors.progress_bar = primary;
            theme.colors.link = primary;
            theme.colors.link_hover = primary_hover;
            theme.colors.link_active = primary_active;

            theme.colors.background = rgb(0xffffff).into();
            theme.colors.foreground = rgb(0x0f172a).into();
            theme.colors.secondary = rgb(0xf1f5f9).into();
            theme.colors.secondary_hover = rgb(0xe2e8f0).into();
            theme.colors.secondary_active = rgb(0xcbd5e1).into();
            theme.colors.secondary_foreground = rgb(0x0f172a).into();
            theme.colors.muted = rgb(0xf1f5f9).into();
            theme.colors.muted_foreground = rgb(0x64748b).into();
            theme.colors.accent = rgb(0xf1f5f9).into();
            theme.colors.accent_foreground = rgb(0x0f172a).into();
            theme.colors.border = rgb(0xe2e8f0).into();
            theme.colors.input = rgb(0xcbd5e1).into();
            theme.colors.popover = rgb(0xffffff).into();
            theme.colors.popover_foreground = rgb(0x0f172a).into();
            theme.colors.title_bar = rgb(0xf8fafc).into();
            theme.colors.title_bar_border = rgb(0xe2e8f0).into();
            theme.colors.status_bar = rgb(0xf8fafc).into();
            theme.colors.status_bar_border = rgb(0xe2e8f0).into();
            theme.colors.table = rgb(0xffffff).into();
            theme.colors.table_head = rgb(0xf8fafc).into();
            theme.colors.table_head_foreground = rgb(0x475569).into();
            theme.colors.table_even = rgb(0xf8fafc).into();
            theme.colors.table_hover = rgb(0xf1f5f9).into();
            theme.colors.table_row_border = rgb(0xf1f5f9).into();
            theme.colors.table_active = hsla(221. / 360., 0.83, 0.53, 0.11);
            theme.colors.table_active_border = primary;
        }
    });
}
