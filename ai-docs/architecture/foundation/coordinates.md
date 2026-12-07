# 3D 坐标系与单位

世界空间采用右手系。+X 向右，+Y 向上，+Z 向后。无旋转时，物体和相机的局部前方为 -Z。位置、尺寸和位移以米计，速度以米每秒计，角度以弧度计。界面可把角度转换为度数。该约定与锁定的 Bevy 0.20.1 相机一致，Bevy 官方移动示例也把 W 映射为局部 -Z。[Bevy `Camera3d`](https://github.com/bevyengine/bevy/blob/v0.20.1/crates/bevy_camera/src/components.rs#L16-L22) · [Bevy 移动示例](https://github.com/bevyengine/bevy/blob/v0.20.1/examples/movement/physics_in_fixed_timestep.rs#L308-L331)

变换分解为以米为单位的平移、单位四元数旋转和无量纲缩放。缩放目前仅用于视觉和碰撞形状。运行时的朝向用 `glam::Quat` 表达。编辑或第一人称输入使用欧拉角时，按 `YXZ` 顺序组合偏航和俯仰，偏航绕 +Y，俯仰绕局部 +X。第一人称相机的翻滚为零，地面移动方向只随偏航转动。

`aoidos-foundation` 直接依赖 `glam`，公开 `Vec3`、`Quat`、基础轴和几何计算。灰盒适配器用同一版本的 `Vec3` 和 `Quat` 直接构建 Bevy `Transform`，相机坐标无需换轴。升级 Bevy 时对齐 `bevy_math` 实际解析的 glam 版本，并重跑 `projects_foundation_pose_into_bevy_camera_axes` 适配测试。[依赖管理](../../standards/dependencies.md)

Bevy 的立方体贴图面采用左手 Y-up 采样约定。相机使用 reverse-Z 投影，远平面深度为 0。这两项分别作用于纹理采样和深度投影，世界轴和单位按上述约定处理。需要转换坐标的外部资产由未来的导入适配器处理。[Bevy cubemap 面](https://github.com/bevyengine/bevy/blob/v0.20.1/crates/bevy_camera/src/primitives.rs#L338-L344) · [Bevy 相机深度](https://github.com/bevyengine/bevy/blob/v0.20.1/crates/bevy_camera/src/components.rs#L58-L65)

当前 L1 继续使用离散时钟、领域 ID 和意图。灰盒的 `f32` 位置、旋转和碰撞都留在表现层。进入区域时只向 L1 提交已有的离散意图，会话状态、checkpoint 和重放序列保持现有契约。未来如需可重放的空间模拟，数值表示、缩放与跨平台精度应单独定义。[模拟与确定性](../simulation/README.md)
