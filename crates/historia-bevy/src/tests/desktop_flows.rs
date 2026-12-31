//! 本地通过 Bevy 页面与按钮观察器验证桌面流程，不安装窗口后端或渲染器。

use std::error::Error;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::text::EditableText;
use bevy::ui_widgets::{Activate, Button};
use bevy::window::{AppLifecycle, PrimaryWindow, WindowFocused};
use yuki_platform::staging::Staging;

use crate::desktop_host::StartupScenario;
use crate::navigation::Page;
use crate::scenario_source::LocalScenarios;
use crate::session_host::Host;
use crate::ui::{ClockLabel, FastForwardField};

type TestResult = Result<(), Box<dyn Error>>;

struct Desktop(App);

impl Desktop {
    fn new(catalog: &Path, saves: &Path, language: &str) -> Self {
        let source = LocalScenarios::new(Some(catalog.to_owned()));
        let mut host = Host::new(source, language.to_owned(), false);
        host.set_save_directory(saves.to_owned());
        let mut app = App::new();
        // 只创建窗口组件供标题系统读写。时间由测试控制，轮询后台任务不消耗模拟分钟。
        app.add_plugins(StatesPlugin)
            .init_resource::<Time>()
            .init_resource::<Time<Real>>()
            .init_resource::<Assets<Font>>()
            .add_message::<MouseWheel>()
            .add_message::<AppLifecycle>()
            .add_message::<WindowFocused>();
        app.world_mut().spawn((PrimaryWindow, Window::default()));
        crate::configure_desktop(
            &mut app,
            host,
            StartupScenario {
                path: None,
                scene: None,
            },
        );
        Self(app)
    }

    fn wait<T>(
        &mut self,
        page: Page,
        label: &str,
        mut find: impl FnMut(&mut World) -> Option<T>,
    ) -> Result<T, Box<dyn Error>> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.0.update();
            let world = self.0.world_mut();
            let current = *world.resource::<State<Page>>().get();
            if current == page
                && matches!(world.resource::<NextState<Page>>(), NextState::Unchanged)
                && let Some(found) = find(world)
            {
                return Ok(found);
            }
            if Instant::now() >= deadline {
                let mut texts = world.query::<&Text>();
                let shown: Vec<_> = texts.iter(world).map(|text| &text.0).take(24).collect();
                return Err(
                    format!("等待 {page:?} 的 {label:?} 超时，当前 {current:?} {shown:?}").into(),
                );
            }
            std::thread::yield_now();
        }
    }

    fn see(&mut self, page: Page, text: &str) -> TestResult {
        self.wait(page, text, |world| {
            world
                .query::<&Text>()
                .iter(world)
                .any(|label| label.contains(text))
                .then_some(())
        })
    }

    fn button(world: &mut World, label: &str) -> Option<Entity> {
        let mut buttons = world.query_filtered::<(Entity, &Children), With<Button>>();
        let mut matches = buttons.iter(world).filter_map(|(entity, children)| {
            children
                .iter()
                .any(|child| world.get::<Text>(child).is_some_and(|text| text.0 == label))
                .then_some(entity)
        });
        let found = matches.next()?;
        assert_eq!(matches.next(), None, "按钮重复 {label:?}");
        Some(found)
    }

    #[cfg(feature = "workshop")]
    fn check_save_buttons(&mut self, visible: bool) {
        for slot in crate::storage::Slot::ALL {
            let label = format!("存到槽位 {}", slot.number());
            let button = Self::button(self.0.world_mut(), &label);
            assert_eq!(button.is_some(), visible, "保存按钮 {label:?}");
        }
    }

    fn press(&mut self, page: Page, label: &str) -> TestResult {
        let entity = self.wait(page, label, |world| Self::button(world, label))?;
        self.0.world_mut().trigger(Activate { entity });
        self.0.update();
        Ok(())
    }

    fn check_clock(&mut self, expected: &str) -> TestResult {
        // 纪事也可能包含同一时刻，单独读时钟组件以免误判。
        let world = self.0.world_mut();
        let clock = world
            .query_filtered::<&Text, With<ClockLabel>>()
            .single(world)?;
        assert_eq!(clock.0, expected, "页面时钟");
        Ok(())
    }

    fn jump_target(&mut self) -> Result<String, Box<dyn Error>> {
        self.wait(Page::InSession, "快轉欄位", |world| {
            let mut fields = world.query_filtered::<&EditableText, With<FastForwardField>>();
            fields
                .single(world)
                .ok()
                .map(|field| field.value().to_string())
        })
    }

    fn jump(&mut self, target: &str, submit: &str) -> TestResult {
        let world = self.0.world_mut();
        let mut fields = world.query_filtered::<&mut EditableText, With<FastForwardField>>();
        *fields.single_mut(world)? = EditableText::new(target);
        self.press(Page::InSession, submit)
    }
}

#[test]
#[ignore = "本地按需验证跨页面的桌面操作"]
fn recover_a_slot_and_finish_the_letter_after_restart() -> TestResult {
    let directory = Staging::create(&std::env::temp_dir(), "historia slot flow")?;
    let saves = directory.path();
    let catalog = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
    let slot = saves.join("slot-1.sqlite3");
    let original = b"damaged save";
    fs::write(&slot, original)?;

    let mut game = Desktop::new(&catalog, saves, "zh-Hans");
    game.see(Page::Menu, "槽位 1 · 存档已损坏")?;
    game.see(Page::Menu, "槽位 2 · 空")?;
    let version =
        historia_luau::load_scene_named(&catalog.join("verification"), Some("letter"))?.version;
    game.press(Page::Menu, &format!("小镇来信 · {version} · 模组"))?;
    game.press(Page::InSession, "推进到下一时间节点")?;
    game.see(Page::InSession, "这封信由谁送过河？")?;
    game.check_clock("日序 1 · 08:00")?;
    game.press(Page::InSession, "存到槽位 1")?;
    game.press(Page::InSession, "直接覆盖")?;
    game.see(Page::InSession, "确认直接覆盖原存档？")?;
    game.press(Page::InSession, "取消")?;
    game.see(Page::InSession, "亲自到渡口送信")?;
    assert_eq!(fs::read(&slot)?, original, "取消后必须保留原件");

    game.press(Page::InSession, "English")?;
    game.press(Page::InSession, "Save to slot 1")?;
    game.press(Page::InSession, "Archive and create")?;
    assert_eq!(fs::read(&slot)?, original, "二次确认前原件不应改变");
    game.press(Page::InSession, "Confirm archive and create")?;
    game.see(Page::InSession, "Saved to slot 1")?;
    game.see(Page::InSession, "Previous save archived to")?;
    let files = fs::read_dir(saves)?.collect::<Result<Vec<_>, _>>()?;
    let backups: Vec<_> = files
        .iter()
        .map(fs::DirEntry::path)
        .filter(|path| path.extension().is_some_and(|ext| ext == "bak"))
        .collect();
    assert_eq!(backups.len(), 1, "只能归档一份原件");
    assert_eq!(fs::read(&backups[0])?, original, "备份须逐字节保留原件");
    let archived = fs::read(&slot)?;
    game.press(Page::InSession, "Save to slot 1")?;
    game.see(Page::InSession, "Overwrite slot 1")?;
    for label in ["Back to content list", "Save to slot 2", "繁體中文"] {
        assert!(
            Desktop::button(game.0.world_mut(), label).is_none(),
            "确认期间不应显示 {label}"
        );
    }
    game.press(Page::InSession, "Cancel")?;
    game.see(Page::InSession, "Who will carry the letter across?")?;
    assert_eq!(fs::read(&slot)?, archived, "取消覆盖不应改写存档");
    game.press(Page::InSession, "Back to content list")?;
    game.see(Page::Menu, "Slot 1 · Available")?;
    drop(game);

    // 用副本模拟旧结构，保留槽位 1 的真实归档恢复结果。
    let legacy = saves.join("slot-2.sqlite3");
    fs::copy(&slot, &legacy)?;
    let database = rusqlite::Connection::open(&legacy)?;
    let integrity: String =
        database.pragma_query_value(None, "integrity_check", |row| row.get(0))?;
    assert_eq!(integrity, "ok", "归档后保存的数据库应可读");
    database.pragma_update(None, "user_version", 1)?;
    drop(database);

    let mut game = Desktop::new(&catalog, saves, "en");
    game.see(Page::Menu, "Slot 1 · Available")?;
    game.see(Page::Menu, "Slot 2 · Unsupported save version")?;
    game.see(Page::Menu, "Slot 3 · Empty")?;
    game.press(Page::Menu, "Load slot 1")?;
    game.see(Page::InSession, "Who will carry the letter across?")?;
    game.check_clock("Day 1 · 08:00")?;
    game.press(Page::InSession, "繁體中文")?;
    game.press(Page::InSession, "親自到渡口送信")?;
    game.see(Page::InSession, "你把信包在油紙裡，帶去渡口。")?;
    game.jump("invalid", "快轉")?;
    game.see(Page::InSession, "請輸入有效的模擬分鐘")?;
    game.check_clock("日序 1 · 08:00")?;
    game.jump("750", "快轉")?;
    let target = game.jump_target()?;
    game.check_clock("日序 1 · 12:30")?;
    assert_eq!(target, "750", "跨帧快进后应保留目标分钟");
    game.jump("1080", "快轉")?;
    game.see(
        Page::InSession,
        "入夜前，你在對岸送到了信，也帶回了給小鎮的回音。",
    )?;
    game.check_clock("日序 1 · 18:00")?;
    let world = game.0.world_mut();
    let window = world
        .query_filtered::<&Window, With<PrimaryWindow>>()
        .single(world)?;
    assert_eq!(window.title, "Aoidos Historia · 往事錄");
    game.press(Page::InSession, "返回內容列表")?;
    game.press(Page::Menu, "讀取欄位 1")?;
    game.press(Page::InSession, "親自到渡口送信")?;
    assert_eq!(game.jump_target()?, "", "重新读档不应沿用上一局的目标");
    Ok(())
}

#[cfg(feature = "workshop")]
#[test]
#[ignore = "本地按需验证工坊试玩、控制台与本机模组目录"]
fn preview_then_reopen_the_saved_mod_from_the_menu() -> TestResult {
    let directory = Staging::create(&std::env::temp_dir(), "historia workshop flow")?;
    let catalog = directory.path().join("mods");
    let saves = directory.path().join("saves");
    fs::create_dir(&catalog)?;
    fs::create_dir(&saves)?;
    let draft = historia_workshop::Draft::default();
    let mut game = Desktop::new(&catalog, &saves, "zh-Hans");
    game.see(Page::Menu, "槽位 1 · 空")?;
    game.press(Page::Menu, "模组工坊")?;
    game.press(Page::Workshop, "展开调试控制台")?;
    game.press(Page::Workshop, "试玩")?;
    game.press(Page::InSession, "推进到下一时间节点")?;
    game.see(Page::InSession, "opening ← – · 提交")?;
    game.check_save_buttons(false);
    game.press(Page::InSession, &draft.left_option)?;
    game.see(Page::InSession, &draft.left_ending)?;
    game.see(Page::InSession, "reply → left")?;
    game.check_save_buttons(false);
    game.press(Page::InSession, "回到工坊")?;
    game.see(Page::Workshop, "收起调试控制台")?;
    game.see(Page::Workshop, "reply → left")?;
    game.press(Page::Workshop, "保存")?;
    game.see(Page::Workshop, "已保存 · ")?;
    game.press(Page::Workshop, "返回")?;
    game.press(
        Page::Menu,
        &format!("{} · {} · 模组", draft.title, draft.version),
    )?;
    game.press(Page::InSession, "推进到下一时间节点")?;
    game.press(Page::InSession, &draft.right_option)?;
    game.see(Page::InSession, &draft.right_ending)?;
    game.check_save_buttons(true);
    game.press(Page::InSession, "返回内容列表")?;
    game.see(Page::Menu, "槽位 1 · 空")?;
    for entry in fs::read_dir(&saves)? {
        let path = entry?.path();
        assert_ne!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("sqlite3"),
            "试玩不应写入玩家存档 {}",
            path.display()
        );
    }
    Ok(())
}
