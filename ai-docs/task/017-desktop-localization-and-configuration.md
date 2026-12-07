# 017 — 桌面本地化、诊断与用户配置

- 状态：`implemented`
- 依赖：[008 — 语言分支与繁体中文](008-locale-routing.md)、[016 — 可复用引擎边界与工坊隔离](016-reusable-engine-boundaries.md)
- 来源：[工坊语言 #26](https://github.com/Aoidos-Games/aoidos-historia/issues/26) · [字体 #27](https://github.com/Aoidos-Games/aoidos-historia/issues/27) · [错误文案 #28](https://github.com/Aoidos-Games/aoidos-historia/issues/28) · [存档兼容 #29](https://github.com/Aoidos-Games/aoidos-historia/issues/29) · [日志 #30](https://github.com/Aoidos-Games/aoidos-historia/issues/30) · [配置 #31](https://github.com/Aoidos-Games/aoidos-historia/issues/31)

## 目标与范围

工坊读取会话使用的界面语言。玩家可见诊断采用相同语言，日志保留技术细节。繁体使用配套内置的 Noto Sans TC，简体与英文使用 SC，两者都保留系统字体回退。按 v1 实际表现记录[存档兼容](../architecture/storage/lifecycle.md)。

## 设计与实施

桌面运行时通过单一 Bevy `LogPlugin` 接入 tracing。用户首次启动可加载选填的版本化 TOML，CLI 覆盖已提供的设置。应用运行期间保持只读配置。[语言选择与回退](../architecture/i18n/language-resolution.md) · [字体策略](../../assets/fonts/README.md) · [桌面用户配置](../architecture/application/configuration.md) · [运行时诊断](../architecture/foundation/diagnostics.md)

## 验收与验证

- [x] 工坊标题、操控与常见反馈覆盖简体、繁体和英文，并跟随当前宿主语言。
- [x] 内置 SC 与 TC 都能加载，繁体启动和会话内切换均优先采用 TC，`--licenses` 覆盖两款字体。
- [x] 中文界面本地化领域、存档和包诊断。三语宿主提示和详细日志仍可读。
- [x] 配置覆盖路径、缺失、版本拒绝、无效数据和 CLI 优先级。存档 v1 回归通过。
- [x] 真实桌面保留原有运行与冒烟输出，tracing 不参与确定性重放。

| 命令或环境 | 结果 |
| --- | --- |
| `cargo test --locked -p historia-bevy --features workshop` | 78 项通过，覆盖三语工坊、版本冲突、字体注册和语言切换、领域及坏档诊断。 |
| macOS ARM64 桌面启动和 `--licenses` | 启动时用繁体 CLI 覆盖简体 TOML，真实窗口通过《渡口茶棚》冒烟。许可证输出列出 SC 和 TC。 |
| 配置文件启动失败与强制无图形适配器 | 无效配置以非零退出并说明文件路径。真实桌面可提示未知字段并保持文件内容。无适配器在默认过滤或关闭日志时均输出一条诊断。 |
