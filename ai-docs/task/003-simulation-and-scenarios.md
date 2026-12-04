# 003 — 离散模拟、Luau 剧本和双语 Demo

- 状态：implemented
- 依赖：[002 — game-TBD 选择性移植与优化](002-game-tbd-migration.md)

## 目标

把 002 交付的宿主、规则和加载能力装配成首个可玩切片，完成[会话与时钟](../architecture/simulation/README.md)、[应用界面](../architecture/application/README.md)及[国际化](../architecture/i18n/README.md)的闭环。实际 Luau 源码、剧本数据与新增行为测试加入 001 的质量入口。

## 验收

- [x] 《小镇来信》可运行到至少两个不同结局。《城门开时》通过同一入口验证两种出身共享事件。
- [x] 同输入得到同顺序与结果。重复选择和无效命令保留上次成功状态。
- [x] 验证默认倍率、暂停、调速和快进，遇到待选事件时停在准确的模拟时刻。
- [x] 真实 Luau 集成与负向夹具覆盖回调、语法错误、超限、无效路径和版本冲突。
- [x] 格式、类型和剧本校验通过工具链检查。双语切换更新当前事件和既有时间线，中文字符可正确显示。

## 验证与剩余项

`cargo quality` 和 `cargo luau-coverage` 通过。macOS ARM64 窗口核对出身选择、快进至第 360 分钟、结局、中文显示与会话内语言切换，时钟边界由可控时钟测试验证。Linux 与 Windows 原生交互验收待补。
