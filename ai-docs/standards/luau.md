# Luau 工程规范

剧本协议见[脚本 API](../architecture/scenarios/script-api.md)，源码位置见[源码布局](../architecture/scenarios/source-layout.md)。运行时版本见[依赖管理](dependencies.md)。

## 作者侧

- 第一方脚本使用 `.luau`、`--!strict` 和清楚的回调类型。StyLua 以 `Luau` 方言运行，Luau LSP CLI 使用 standard 平台。二者从仓库锁定工具执行；CI 使用与运行时 API 一致的 `.d.luau`。校验自定义定义文件、声明与真实绑定、源文件扩展和入口回调。允许外部剧本使用的 API 以 Rust 协议为准。[Luau 类型检查](https://luau.org/typecheck/)、[StyLua 配置](https://github.com/JohnnyMorganz/StyLua#configuring-runtime-syntax-selection)、[Luau LSP](https://github.com/JohnnyMorganz/luau-lsp)
- 用具名 `type` 描述请求、只读上下文和返回值。多个事件或命令以字面量标签区分，使用类型收窄后访问特有字段。可选字段明确缺省含义，用小范围类型注解表达真正的联合与可选结构。[Luau 类型系统](https://luau.org/typecheck/)
- 影响结果的遍历使用稳定序列，ID、模拟分钟和数值范围按领域规则处理。Luau 回调以输入事件和快照为依据，通过命令表达状态变化。函数、协程和哈希表迭代顺序不作为故事进度。
- 剧本用稳定 ID 引用人物、选择和来源。当前 `RecordMoment` 只向 Rust 提交词条键，文本由显示层组装。请勿向该命令添加尚未启用的[纪事参数](../architecture/i18n/narrative.md#纪事与存读档)。脚本诊断可以打印开发信息，玩家可见诊断走宿主翻译键和上下文。

## 宿主侧

- 单一宿主执行上下文拥有 VM。各次规则求值使用独立脚本环境，从已校验入口和显式状态起步。用 mlua 的 `sandbox`、`set_memory_limit` 和 `set_interrupt` 约束内存与执行。预算涵盖入口加载与回调，宿主只提供有界函数，并单独追踪是否超限，以便脚本错误处理发生后仍能拒绝结果。[Luau 嵌入沙盒](https://luau.org/sandbox/)、[mlua VM API](https://docs.rs/mlua/0.12.3/mlua/struct.Lua.html)
- 由宿主加载验证过的 UTF-8 源码，路径限于剧本包。每次调用只外露本次所需事实与函数，通用文件、网络、进程、宿主时钟和 Bevy ECS 保持在宿主侧。热重载由[包加载流程](../architecture/scenarios/loading.md)验证候选，再切换视图。打包和发布考虑源码归属及来源完整性。
- `api_version = 2` 的 `tostring` 为无自定义 `__tostring` 的引用值提供稳定的类型文本。参与规则、词条键及跨次复验输入的值应由标量、稳定 ID 或明确的数据字段组成。宿主诊断统一显示原生引用地址的占位文本。
- 边界使用有所有权的领域数据，明示字符串编码、表形状、数量、精度和 ID 有效期。Rust 对返回数组与元素逐项解码，验证长度、连续索引、字段和标签，拒绝错类型、非有限数、越界值、未知命令和未声明 ID。Lua 数值与 Rust 整数的精确范围见[数值、单位与边界](rust.md#数值单位与边界)。

## 诊断与验证

诊断携带包 ID、入口相对路径、事件 ID、错误阶段和可用的脚本位置。下列阶段的错误保留稳定分类，界面可本地化，日志保留技术上下文。

| 阶段 | 示例与验证 |
| --- | --- |
| 包读取与解析 | 清单缺文件、入口越界、无效编码、版本不支持。CLI 与应用得到同源诊断。 |
| 类型与编译 | CLI 识别不合法类型，运行时识别无法编译的源码。用相同宿主声明和代表性语法验证已锁定的分析工具与实际 VM。 |
| 求值预算 | 调用、内存或输出超额时终止并报告。真实 VM 用例验证错误边界和恢复。 |
| 解码与提交 | 错误命令、错误选择、无效数值及后续命令失败触发整步回滚。按[领域提交协议](../architecture/simulation/transactions.md)比较执行前后的状态。 |

类型检查与运行时测试各自执行。更新宿主 API 时同步 Rust 命令解码、`.d.luau`、测试夹具和文档。跨时钟、随机与事务的行为由领域用例验证，测试资产遵循[根目录布局](testing.md)。
