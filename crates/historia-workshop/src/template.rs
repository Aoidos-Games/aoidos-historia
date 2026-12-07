//! 工作坊内置双选项故事模板定义与兼容性校验。

use historia_core::{Id, Minute};
use historia_luau::Scenario;

use super::{EDITOR_SCHEMA, WorkshopError};

/// 内置双选项模板的协议版本、世界结构与词条键定义。
pub(super) struct TemplateSpec {
    pub(super) api_version: u32,
    pub(super) default_locale: &'static str,
    pub(super) entry: &'static str,
    pub(super) protagonist: &'static str,
    pub(super) opening_event: &'static str,
    pub(super) choice: &'static str,
    pub(super) left_option: &'static str,
    pub(super) right_option: &'static str,
    pub(super) title_key: &'static str,
    pub(super) opening_key: &'static str,
    pub(super) choice_key: &'static str,
    pub(super) left_option_key: &'static str,
    pub(super) right_option_key: &'static str,
    pub(super) left_ending_key: &'static str,
    pub(super) right_ending_key: &'static str,
    pub(super) default_choice_prompt: &'static str,
}

pub(super) const TEMPLATE: TemplateSpec = TemplateSpec {
    api_version: 1,
    default_locale: "zh-Hans",
    entry: "main.luau",
    protagonist: "player",
    opening_event: "opening",
    choice: "reply",
    left_option: "left",
    right_option: "right",
    title_key: "scene.title",
    opening_key: "event.opening",
    choice_key: "choice.reply",
    left_option_key: "option.left",
    right_option_key: "option.right",
    left_ending_key: "ending.left",
    right_ending_key: "ending.right",
    default_choice_prompt: "你会怎么做？",
};

impl TemplateSpec {
    /// 返回默认语言词表必须包含的全部模板词条键。
    pub(super) const fn required_keys(&self) -> [&'static str; 7] {
        [
            self.title_key,
            self.opening_key,
            self.choice_key,
            self.left_option_key,
            self.right_option_key,
            self.left_ending_key,
            self.right_ending_key,
        ]
    }

    /// 构造与模板世界校验完全一致的 `world.toml` 内容。
    pub(super) fn world_toml(&self) -> String {
        format!(
            "protagonist = \"{}\"\npeople = [\"{}\"]\nevents = [\"{}\"]\n\n[choices]\n{} = [\"{}\", \"{}\"]\n\n[[schedule]]\nevent = \"{}\"\nminute = 0\n",
            self.protagonist,
            self.protagonist,
            self.opening_event,
            self.choice,
            self.left_option,
            self.right_option,
            self.opening_event,
        )
    }
}

/// 校验剧本是否完全符合内置工作坊双选项模板。
pub(super) fn ensure_template(
    scenario: &Scenario,
    editor_schema: Option<u32>,
) -> Result<(), WorkshopError> {
    check_manifest(scenario, editor_schema)?;
    check_script(scenario)?;
    check_world(scenario)?;
    check_messages(scenario)?;
    Ok(())
}

fn check_manifest(scenario: &Scenario, editor_schema: Option<u32>) -> Result<(), WorkshopError> {
    if editor_schema != Some(EDITOR_SCHEMA) || scenario.api_version != TEMPLATE.api_version {
        return Err(template_error(
            scenario,
            "剧本未声明兼容的 editor_schema = 1",
        ));
    }
    if scenario.title_key != TEMPLATE.title_key
        || scenario.default_locale != TEMPLATE.default_locale
    {
        return Err(template_error(scenario, "清单不符合工作坊模板"));
    }
    Ok(())
}

fn check_script(scenario: &Scenario) -> Result<(), WorkshopError> {
    if !known_template_script(&scenario.source) {
        return Err(template_error(
            scenario,
            "入口已被手工修改，不能作为模板草稿重新打开",
        ));
    }
    Ok(())
}

fn check_world(scenario: &Scenario) -> Result<(), WorkshopError> {
    let world = &scenario.world;
    let people_match = world.protagonist.as_str() == TEMPLATE.protagonist
        && world.people.len() == 1
        && world
            .people
            .iter()
            .any(|person| person.as_str() == TEMPLATE.protagonist);
    let events_match = world.events.len() == 1
        && world
            .events
            .iter()
            .any(|event| event.as_str() == TEMPLATE.opening_event);
    let state_empty = world.facts.is_empty() && world.relationships.is_empty();
    let choices_match = world.choices.len() == 1
        && world
            .choices
            .iter()
            .find(|(choice, _)| choice.as_str() == TEMPLATE.choice)
            .is_some_and(|(_, options)| {
                options.iter().map(Id::as_str).collect::<Vec<_>>()
                    == [TEMPLATE.left_option, TEMPLATE.right_option]
            });
    let schedule_match = world.schedule.len() == 1
        && world.schedule[0].event.as_str() == TEMPLATE.opening_event
        && world.schedule[0].minute == Minute(0);

    if !(people_match && events_match && state_empty && choices_match && schedule_match) {
        return Err(template_error(scenario, "世界数据不符合工作坊模板"));
    }
    Ok(())
}

fn check_messages(scenario: &Scenario) -> Result<(), WorkshopError> {
    if TEMPLATE
        .required_keys()
        .iter()
        .any(|key| scenario.text(TEMPLATE.default_locale, key).is_none())
    {
        return Err(template_error(scenario, "默认语言缺少工作坊模板词条"));
    }
    Ok(())
}

fn template_error(scenario: &Scenario, detail: &str) -> WorkshopError {
    WorkshopError::Invalid {
        path: scenario.entry_path.clone(),
        detail: detail.to_owned(),
    }
}

/// 判断源码是否匹配当前模板或已发布的兼容历史模板。
pub(super) fn known_template_script(source: &str) -> bool {
    source == generated_script() || source == include_str!("workshop/template-legacy-schema-1.luau")
}

/// 返回当前内置工作坊生成的 Luau 模板脚本源码。
pub(super) fn generated_script() -> &'static str {
    include_str!("workshop/template.luau")
}
