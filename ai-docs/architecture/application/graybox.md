# 第一人称灰盒

从仓库根目录运行 `cargo run --locked --features graybox --bin aoidos-graybox`。点击窗口捕获鼠标，移动鼠标转向，按 WASD 行走，按 Esc 释放鼠标。进入青色区域后，HUD 显示第 1 分钟的抵达记录。

关卡用内置平面和盒子构造。地面固定为 `y = 0 m`，视点高度为 `1.65 m`。水平移动速度为 `4 m/s`，斜向输入归一化，每帧先后沿 X、Z 轴扫掠角色包围盒以阻挡墙面和障碍。角色中心实际走过的路径进入区域时，适配器将稳定 ID `historia:graybox/arrival-trigger` 映射到 `Intent::AdvanceTo(Minute(1))`。灰盒独立会话用 L1 调用规则提交一条 `event.arrival` 时间线记录，HUD 读取已提交快照。一次运行只尝试提交一次，提交错误显示在 HUD。[3D 坐标系与单位](../foundation/coordinates.md) · [资产标识与引用](../foundation/asset-identity.md)

给运行命令追加 `-- --smoke` 可验证窗口渲染。冒烟路径依次穿过区域、抵住外墙并返回穿过区域，核对 HUD 中唯一的抵达记录并通过 GPU 回读验证窗口有画面。窗口命令需要兼容的图形适配器和可用的桌面显示环境。无窗口环境可以运行 `cargo test --locked -p historia-bevy --features graybox --bin aoidos-graybox`，验证碰撞、相机映射、区域进入、重复经过和 HUD 文本更新。

灰盒借助区域进入验证离散意图与表现反馈的连接。正式剧本的[玩家行动与到场资格](../simulation/player-actions.md)仍在规划，灰盒没有向脚本派发动作事件。历史剧本沿用已有的资产映射边界，锚点和历史场景分别维护各自的契约。[资产标识与引用](../foundation/asset-identity.md) · [历史锚点](../simulation/anchors.md) · [历史场景表现](historical-presentation.md)
