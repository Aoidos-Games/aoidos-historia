//! 桌面界面共享字体加载与文字样式。

use bevy::prelude::*;

const UI_FONT: Handle<Font> = bevy::asset::uuid_handle!("f10948e8-3275-49ae-a39b-fc5e31e262b2");

pub(crate) fn load_font(mut fonts: ResMut<Assets<Font>>) {
    let bytes = include_bytes!("../../../assets/fonts/NotoSansSC-Regular.otf");
    if let Err(error) = fonts.insert(UI_FONT.id(), Font::from_bytes(bytes.to_vec())) {
        error!("无法注册内置字体：{error}");
    }
}

pub(crate) fn text_style(size: f32) -> TextFont {
    TextFont {
        font: FontSource::list([FontSource::Handle(UI_FONT), FontSource::sans_serif()]),
        ..TextFont::from_font_size(size)
    }
}
