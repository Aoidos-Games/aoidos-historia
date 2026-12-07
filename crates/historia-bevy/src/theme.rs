//! 桌面界面共享字体加载与文字样式。

use bevy::prelude::*;

use crate::session_host::UiLocale;

const FONT_SC: Handle<Font> = bevy::asset::uuid_handle!("f10948e8-3275-49ae-a39b-fc5e31e262b2");
const FONT_TC: Handle<Font> = bevy::asset::uuid_handle!("63c34223-8241-4d13-a644-794fd432c53f");
const SC_BYTES: &[u8] = include_bytes!("../../../assets/fonts/NotoSansSC-Regular.otf");
const TC_BYTES: &[u8] = include_bytes!("../../../assets/fonts/NotoSansTC-Regular.otf");

pub(crate) fn load_fonts(mut fonts: ResMut<Assets<Font>>) {
    for (name, handle, bytes) in [
        ("Noto Sans SC", FONT_SC, SC_BYTES),
        ("Noto Sans TC", FONT_TC, TC_BYTES),
    ] {
        if let Err(error) = fonts.insert(handle.id(), Font::from_bytes(bytes.to_vec())) {
            tracing::error!(font = name, error = %error, "无法注册内置字体");
        }
    }
}

pub(crate) fn text_style(size: f32, locale: UiLocale) -> TextFont {
    let primary = match locale {
        UiLocale::TraditionalChinese => FONT_TC,
        UiLocale::SimplifiedChinese | UiLocale::English => FONT_SC,
    };
    TextFont {
        font: FontSource::list([FontSource::Handle(primary), FontSource::sans_serif()]),
        ..TextFont::from_font_size(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_both_faces_and_prioritizes_the_traditional_face_only_for_hant() {
        let mut app = App::new();
        app.init_resource::<Assets<Font>>()
            .add_systems(PreStartup, load_fonts);
        app.update();

        let fonts = app.world().resource::<Assets<Font>>();
        for (locale, primary) in [
            (UiLocale::SimplifiedChinese, FONT_SC),
            (UiLocale::TraditionalChinese, FONT_TC),
            (UiLocale::English, FONT_SC),
        ] {
            let expected = FontSource::list([
                FontSource::Handle(primary.clone()),
                FontSource::sans_serif(),
            ]);
            assert_eq!(text_style(17.0, locale).font, expected, "{locale:?}");
            assert!(fonts.get(&primary).is_some(), "{locale:?}");
        }
    }
}
