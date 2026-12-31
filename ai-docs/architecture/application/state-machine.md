# 应用状态机

桌面用 [`Page`](../../../crates/historia-bevy/src/navigation.rs) 表示当前页面。进入 `InSession` 后，等待选择、暂停计时和确认存档都留在同一页。控件是否可用还取决于会话阶段和后台操作。

## 页面转移

| 当前页面 | 触发 | 去向与反馈 |
| --- | --- | --- |
| `Menu` | 启动扫描、重新扫描、新开剧本或读取槽位 | 后台任务启动后进入 `Loading`。启动失败时留在菜单并显示诊断 |
| `Loading` | 扫描结束 | 回到 `Menu`，显示目录、槽位和扫描诊断 |
| `Loading` | 新开、读档或工坊试玩装配成功 | 发布会话首个投影，进入 `InSession`。读档后暂停 |
| `Loading` | 失败或取消 | 试玩回到 `Workshop` 的原草稿，其他情况回到 `Menu`。失败显示诊断，取消后丢弃迟到结果 |
| `InSession` | 检查槽位、确认或取消保存 | 留在当前页。确认后才请求检查点，写入结束后显示结果 |
| `InSession` | 退出普通会话 | 先清空活动会话。目录非空时回到 `Menu`。目录为空时尝试扫描，启动成功才进入 `Loading`，启动失败则留在 `InSession` 并显示诊断 |
| `Menu` | 新建模组、编辑模组或从模板创作 | 进入 `Workshop`，初始化或恢复草稿 |
| `Workshop` | 试玩草稿 | 准备完成并成功启动装配后进入 `Loading`。准备或启动失败时保留原草稿 |
| `InSession` | 结束试玩 | 回到 `Workshop` 的原草稿 |
| `Workshop` | 返回内容列表 | 回到 `Menu`，有待处理的刷新请求时重新扫描 |

工坊及相关转移只在启用 [`workshop`](../scenarios/workshop.md) 时可用。页面管理输入焦点、加载反馈与错误提示。

## 同一页上的状态

| 观察到的行为 | 状态归属 |
| --- | --- |
| 等待选择后才能继续，结局可回看纪事 | [领域会话 `Phase`](../simulation/session.md#状态转移) |
| 暂停、调速、失焦后停止累计时间 | [前台计时与流速](../simulation/time-controls.md) |
| 取消后暂时不能再次加载，存档确认期间不能退出 | [宿主操作 `Operation`](../foundation/concurrency.md#宿主操作) |
| 自动推进期间收到点击，或切换会话后收到旧结果 | [模拟请求与会话代际](../foundation/concurrency.md#会话代际与发布) |

[界面投影](presentation.md)读取已发布的会话结果。输入、轮询和绘制的同帧顺序见 [Bevy 调度](../../standards/bevy.md#桌面-update-顺序)。
