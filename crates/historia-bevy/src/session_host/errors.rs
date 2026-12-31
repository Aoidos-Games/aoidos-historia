//! 将领域、存档和包诊断投影为桌面应用文案。

use historia_core::{ApplyError, DomainError};
use historia_luau::{PackageError, ScriptError, ScriptPhase};

use crate::storage::{SaveComponent, StorageError};

use super::UiLocale;

#[derive(Debug)]
pub(super) struct ScriptDiagnostic {
    phase: ScriptPhase,
    detail: String,
}

impl From<&ScriptError> for ScriptDiagnostic {
    fn from(error: &ScriptError) -> Self {
        Self {
            phase: error.phase,
            detail: error.technical_detail(),
        }
    }
}

impl UiLocale {
    pub(super) fn simulation_stopped_error(self) -> String {
        self.label(
            "模拟线程意外退出，请返回列表或工坊后重新开始。",
            "模擬執行緒意外結束，請返回清單或工坊後重新開始。",
            "The simulation stopped unexpectedly. Return to the list or workshop and start again.",
        )
    }

    pub(super) fn apply_error(self, error: &ApplyError<ScriptDiagnostic>) -> String {
        match error {
            ApplyError::Domain(error) => self.domain_error(error),
            ApplyError::Rules { error, .. } => self.script_error(error),
            ApplyError::InvalidCallback { event, callback } => {
                let label = self.label("无效事件回调", "無效的事件回呼", "Invalid event callback");
                format!("{label} · {event} → {callback}")
            }
            ApplyError::CommandLimitExceeded {
                event,
                count,
                limit,
            } => format!(
                "{} · {event} ({count}/{limit})",
                self.label(
                    "事件命令数超出上限",
                    "事件指令數超出上限",
                    "Event exceeded the command limit",
                )
            ),
            ApplyError::InvalidCommand {
                event,
                position,
                error,
            } => {
                let label = self.label("无效事件命令", "無效的事件指令", "Invalid event command");
                format!(
                    "{label} · {event} #{position} · {}",
                    self.domain_error(error)
                )
            }
        }
    }

    pub(super) fn domain_error(self, error: &DomainError) -> String {
        match error {
            DomainError::InvalidId(value) => {
                format!(
                    "{} · {value:?}",
                    self.label("无效 ID", "無效的 ID", "Invalid ID")
                )
            }
            DomainError::UnknownPerson(id) => {
                format!(
                    "{} · {id}",
                    self.label("未知人物", "未知人物", "Unknown person")
                )
            }
            DomainError::UnknownEvent(id) => {
                format!(
                    "{} · {id}",
                    self.label("未知事件", "未知事件", "Unknown event")
                )
            }
            DomainError::UnknownFact(id) => {
                format!(
                    "{} · {id}",
                    self.label("未知事实", "未知事實", "Unknown fact")
                )
            }
            DomainError::UnknownFactValue(id) => {
                format!(
                    "{} · {id}",
                    self.label("未知事实值", "未知事實值", "Unknown fact value")
                )
            }
            DomainError::UnknownChoice(id) => {
                format!(
                    "{} · {id}",
                    self.label("未知选择", "未知選擇", "Unknown choice")
                )
            }
            DomainError::UnknownMessage(key) => {
                format!(
                    "{} · {key:?}",
                    self.label("未知词条", "未知詞條", "Unknown message key")
                )
            }
            DomainError::EmptyChoice(id) => format!(
                "{} · {id}",
                self.label("选择没有选项", "選擇沒有選項", "Choice has no options")
            ),
            DomainError::FactTypeMismatch(id) => format!(
                "{} · {id}",
                self.label(
                    "事实值类型不匹配",
                    "事實值型別不符",
                    "Fact value has the wrong type"
                )
            ),
            DomainError::DuplicateTrigger(id) => format!(
                "{} · {id}",
                self.label(
                    "条件触发器重复",
                    "條件觸發器重複",
                    "Duplicate conditional trigger"
                )
            ),
            DomainError::UnknownPool(id) => {
                format!(
                    "{} · {id}",
                    self.label("未知随机池", "未知隨機池", "Unknown random pool")
                )
            }
            DomainError::ZeroEventWeight => self.label(
                "事件权重必须大于零",
                "事件權重必須大於零",
                "Event weight must be positive.",
            ),
            DomainError::WeightOverflow(id) => format!(
                "{} · {id}",
                self.label(
                    "随机池总权重溢出",
                    "隨機池總權重溢位",
                    "Total random pool weight overflowed"
                )
            ),
            DomainError::InvalidConditionalTrigger { trigger, error } => format!(
                "{} · {trigger} · {}",
                self.label(
                    "无效条件触发器",
                    "無效的條件觸發器",
                    "Invalid conditional trigger"
                ),
                self.domain_error(error)
            ),
            DomainError::InvalidWeightedEvent {
                pool,
                position,
                error,
            } => format!(
                "{} · {pool} #{position} · {}",
                self.label(
                    "无效随机池候选事件",
                    "無效的隨機池候選事件",
                    "Invalid random pool candidate"
                ),
                self.domain_error(error)
            ),
            DomainError::InvalidCheckpoint(_) => self.label(
                "会话检查点无效",
                "會話檢查點無效",
                "The session checkpoint is invalid.",
            ),
            DomainError::UnsupportedRandomVersion(version) => format!(
                "{} · {version}",
                self.label(
                    "不支持的随机算法版本",
                    "不支援的隨機演算法版本",
                    "Unsupported random algorithm version",
                )
            ),
            DomainError::PastMinute { current, requested } => match self {
                Self::SimplifiedChinese => format!(
                    "不能推进到第 {} 分钟，当前为第 {} 分钟",
                    requested.0, current.0
                ),
                Self::TraditionalChinese => format!(
                    "無法推進到第 {} 分鐘，目前為第 {} 分鐘",
                    requested.0, current.0
                ),
                Self::English => format!(
                    "Cannot advance to minute {} from minute {}.",
                    requested.0, current.0
                ),
            },
            DomainError::RelationshipOverflow(id) => format!(
                "{} · {id}",
                self.label(
                    "人物关系数值溢出",
                    "人物關係數值溢位",
                    "Relationship value overflowed"
                )
            ),
            DomainError::FactOverflow(id) => format!(
                "{} · {id}",
                self.label("事实数值溢出", "事實數值溢位", "Fact value overflowed")
            ),
            DomainError::EmptyAnyCondition => self.label(
                "any 条件至少需要一个分支",
                "any 條件至少需要一個分支",
                "An any condition must contain at least one branch.",
            ),
            DomainError::ConditionDepthExceeded { limit } => match self {
                Self::SimplifiedChinese => format!("条件嵌套深度超过上限（{limit} 层）"),
                Self::TraditionalChinese => format!("條件巢狀深度超過上限（{limit} 層）"),
                Self::English => format!("Condition nesting exceeds the limit of {limit}."),
            },
            DomainError::SequenceOverflow => self.label(
                "事件序号已用尽",
                "事件序號已用盡",
                "Event sequence numbers are exhausted.",
            ),
            DomainError::ChoiceInstanceOverflow => self.label(
                "选择实例编号已用尽",
                "選擇實例編號已用盡",
                "Choice instance numbers are exhausted.",
            ),
            DomainError::AdvanceUnavailable => self.label(
                "会话未运行，无法推进",
                "會話未執行，無法推進",
                "The session is not running.",
            ),
            DomainError::ChooseUnavailable => self.label(
                "会话当前没有待处理的选择",
                "會話目前沒有待處理的選擇",
                "The session is not waiting for a choice.",
            ),
            DomainError::TransitionUnavailable => self.label(
                "只有运行中的会话可以进入新阶段",
                "只有執行中的會話可以進入新階段",
                "Only a running session can enter a new phase.",
            ),
            DomainError::StaleChoice { expected, received } => match self {
                Self::SimplifiedChinese => {
                    format!("选择 {} 已失效，当前选择为 {}", received.0, expected.0)
                }
                Self::TraditionalChinese => {
                    format!("選擇 {} 已失效，目前選擇為 {}", received.0, expected.0)
                }
                Self::English => format!(
                    "Choice {} is stale. The current choice is {}.",
                    received.0, expected.0
                ),
            },
            DomainError::UnknownOption { choice, option } => {
                let label = self.label("未知选项", "未知選項", "Unknown option");
                format!("{label} · {choice}/{option}")
            }
            DomainError::EventLimitExceeded { limit } => format!(
                "{} · {limit}",
                self.label(
                    "操作超出事件数量上限",
                    "操作超出事件數量上限",
                    "Action exceeded the event limit"
                )
            ),
        }
    }

    pub(super) fn storage_error(self, error: &StorageError) -> String {
        tracing::warn!(%error, "save storage operation failed");
        self.storage_guidance(error)
    }

    /// 菜单和读档失败时说明恢复入口。已进入确认页时只需展示原因和路径。
    pub(super) fn storage_guidance(self, error: &StorageError) -> String {
        let mut message = self.storage_message(error);
        if matches!(
            error,
            StorageError::Corrupt { .. } | StorageError::Unsupported { .. }
        ) {
            message.push_str(" · ");
            message.push_str(&self.label(
                "在游戏中保存到此槽位时可归档或覆盖原存档",
                "在遊戲中儲存至此欄位時可封存或覆寫原存檔",
                "Save here in game to archive or overwrite the old save.",
            ));
        }
        message
    }

    pub(super) fn storage_message(self, error: &StorageError) -> String {
        let (label, path) = match error {
            StorageError::Io { path, .. } | StorageError::Sqlite { path, .. } => (
                self.label("无法访问存档", "無法存取存檔", "Could not access the save"),
                path,
            ),
            StorageError::Corrupt { path, .. } => (
                self.label("存档已损坏", "存檔已損毀", "The save is corrupt"),
                path,
            ),
            StorageError::Unsupported {
                path,
                component,
                version,
            } => {
                let label = self.label(
                    "存档版本不受支持",
                    "存檔版本不受支援",
                    "Unsupported save version",
                );
                let component = match component {
                    SaveComponent::Schema => self.label("SQLite 结构", "SQLite 結構", "SQLite schema"),
                    SaveComponent::Format => self.label("快照格式", "快照格式", "save format"),
                    SaveComponent::Rules => self.label("规则", "規則", "rules"),
                };
                return format!("{label} · {component} {version} · {}", path.display());
            }
            StorageError::Busy { path, .. } => (
                self.label("槽位正被占用，请稍后重试", "欄位正被占用，請稍後重試", "Save slot in use. Try again later."),
                path,
            ),
            StorageError::Sidecar { path } => (
                self.label(
                    "检测到 SQLite 伴随文件，请关闭其他使用此存档的程序后重试，勿手动删除文件",
                    "偵測到 SQLite 伴隨檔案，請關閉其他使用此存檔的程式後重試，勿手動刪除檔案",
                    "SQLite companion file found. Close other apps using this save and try again. Do not delete the file.",
                ),
                path,
            ),
            StorageError::Stale { path } => (
                self.label(
                    "槽位内容已变更，请重新选择槽位",
                    "欄位內容已變更，請重新選擇欄位",
                    "The save slot changed. Please select the slot again.",
                ),
                path,
            ),
            StorageError::Encode { path, .. } => (
                self.label("无法编码存档", "無法編碼存檔", "Could not encode the save"),
                path,
            ),
            StorageError::Clock(_) => {
                return self.label(
                    "无法确定存档时间",
                    "無法確定存檔時間",
                    "Could not determine the save time.",
                );
            }
            StorageError::SessionId(_) => {
                return self.label(
                    "无法分配会话 ID",
                    "無法配置會話 ID",
                    "Could not allocate a session ID.",
                );
            }
        };
        format!("{label} · {}", path.display())
    }

    pub(super) fn script_error(self, error: &ScriptDiagnostic) -> String {
        let label = match error.phase {
            ScriptPhase::Compile => self.label(
                "剧本脚本编译失败",
                "劇本指令碼編譯失敗",
                "Could not compile the scenario script",
            ),
            ScriptPhase::Entry => self.label(
                "剧本入口加载失败",
                "劇本入口載入失敗",
                "Could not load the scenario entry point",
            ),
            ScriptPhase::Evaluate => self.label(
                "剧本脚本运行失败",
                "劇本指令碼執行失敗",
                "The scenario script failed",
            ),
            ScriptPhase::Budget => self.label(
                "剧本脚本超出运行限制",
                "劇本指令碼超出執行限制",
                "The scenario script exceeded its execution limits",
            ),
            ScriptPhase::Decode => self.label(
                "无法读取剧本命令",
                "無法讀取劇本指令",
                "Could not decode the scenario commands",
            ),
        };
        format!("{label} · {}", error.detail)
    }

    pub(super) fn package_error(self, error: &PackageError) -> String {
        let (label, path) = match error {
            PackageError::Io { path, source } => {
                let label = if source.kind() == std::io::ErrorKind::NotFound {
                    self.label(
                        "找不到剧本文件",
                        "找不到劇本檔案",
                        "Scenario file not found",
                    )
                } else {
                    self.label(
                        "无法读取剧本",
                        "無法讀取劇本",
                        "Could not read the scenario",
                    )
                };
                return format!("{label} · {}\n{source}", path.display());
            }
            PackageError::Toml { path, source } => {
                let label = self.label(
                    "剧本 TOML 解析失败",
                    "劇本 TOML 解析失敗",
                    "Could not parse scenario TOML",
                );
                return format!("{label} · {}\n{source}", path.display());
            }
            PackageError::Version {
                path,
                field,
                found,
                supported,
            } => {
                let label = self.label(
                    "不支持的剧本格式版本",
                    "不支援的劇本格式版本",
                    "Unsupported scenario format version",
                );
                let message = format!(
                    "{label} · {} · {field} {found} ({supported})",
                    path.display()
                );
                let Some(guide) = error.schema_migration_guide() else {
                    return message;
                };
                let hint = self.label(
                    "请按指南将剧本包迁移到",
                    "請依指南將劇本包遷移至",
                    "Follow the guide to migrate this package to",
                );
                return format!("{message}\n{hint} schema_version = {supported}\n{guide}");
            }
            PackageError::Invalid { path, detail } => {
                let label =
                    self.label("剧本校验失败", "劇本驗證失敗", "Scenario validation failed");
                return format!("{label} · {}\n{detail}", path.display());
            }
            PackageError::Domain { path, source } => (self.domain_error(source), path),
            PackageError::DuplicateVersion {
                path,
                other,
                id,
                version,
                scene,
            } => {
                let label = self.label(
                    "剧本版本冲突",
                    "劇本版本衝突",
                    "Conflicting scenario versions",
                );
                return format!(
                    "{label} · {id} {scene} {version} · {} · {}",
                    path.display(),
                    other.display()
                );
            }
        };
        format!("{label} · {}", path.display())
    }
}
