<div align="center">
  <img src="docs/images/logo.png" alt="WinNotch Logo" width="88" />
  <h1>WinNotch</h1>
  <p>用 Rust 和 GPUI 写的轻量级 Windows 顶部刘海与侧边栏效率工具</p>
</div>

<div align="center">
  <img src="docs/images/Demo.gif" alt="WinNotch 顶部刘海预览" width="760" />
</div>

---

所有核心功能全部纯本地运行、零网络依赖，底层直接调用 Win32 原生 API，界面遵循去线留白的极简风格。每个模块都配有独立开关，关掉就会彻底停掉后台轮询并注销快捷键，不留冗余开销。

## 核心功能

### 顶部刘海

平时收在屏幕顶部中央，不打扰正常操作，按优先级动态展示当前最需要关注的信息：

- **AI Coding Agent 状态监控**：内置本地状态接收钩子，支持接入 Antigravity、Claude Code、Codex、OpenCode、pi、oh my pi、hermess。后台跑任务时，刘海实时显示当前是工作中、等待审批、已完成还是报错，不用来回切终端盯进度。
- **贴一贴滚动待办**：从侧边栏随手贴一条文字到刘海上。短文本居中静置，超长文本自动单向无缝滚动；鼠标悬停暂停阅读，点一下直接取消。
- **媒体播放与像素桌面宠物**：内置像素猫位于刘海左侧，会跟着音乐播放节奏律动；当系统 CPU、内存或显卡高负载时，会自动切到流汗过载状态。像素宠物可由`./docs/pets.html`进行制作导出像素文件,将文件置于`features/pet/src/skins`文件夹下，并在`mod.rs`中注册：
``` rust
mod new_pet.rs
const ALL_SKINS: &[PetSkin] = &[
     //新增一行
     register_skin!("new_pet", "新宠物名", new_pet),
 ];
```
- **硬件性能监测**：实时展示 CPU、GPU、内存占用率。GPU 采样直接走 Windows 原生 DXGI + PDH 接口，全品牌显卡通吃，自动追踪所有物理显卡中的最高负载。
- **防冲突**：刘海支持三种模式：智能（根据应用是否全屏鼠标悬停时智能收起）；常驻；避让（鼠标悬停直接收起）。可以按住`alt`键让刘海常驻，不会触发避让。

### 侧边栏工具箱

随时从屏幕边缘呼出，用完即走，解决 Windows 日常高频小痛点：

<div align="center">
  <img src="docs/images/sidebar-tools.png" alt="侧边栏工具箱" width="720" />
</div>

- **文件黑洞**：临时文件中转站。跨目录、跨窗口传文件时直接拖进去暂存，切到目标软件再一次性拖出来。
- **剪贴板历史**：自动记录复制过的文本和图片，随时回溯复用。
- **贴一贴**：轻量待办清单，输入后一键贴到顶部刘海，支持随时切换置顶或删除。
- **锁死侦探**：遇到「文件已在另一程序中打开」删不掉时，直接把文件或文件夹拖进来。底层调用原生 Win32 Restart Manager API 揪出占用进程，普通进程一键结束并自动复检，系统关键进程自动锁定防误杀。
- **贴图板**：把本地图片拖进来（仅记录原文件路径，不额外复制存盘）或直接粘贴剪贴板截图，点击即可弹出无边框置顶参考浮窗。浮窗不占任务栏和 `Alt + Tab`，支持左键拖拽、滚轮调透明度、`Ctrl + 滚轮` 等比缩放、双击或按 `Esc` 收回。

<div align="center">
  <img src="docs/images/sticker-float.png" alt="贴图板悬浮参考图" width="720" />
</div>

### 快捷搜索与窗口置顶

- **快速搜索**：集成 Everything 实现本地文件和应用程序秒级检索。
- **窗口置顶**：全局快捷键一键切换当前活动窗口的置顶状态。

### 设置中心

<div align="center">
  <img src="docs/images/settings.png" alt="WinNotch 设置中心" width="720" />
</div>

- **开关机制**：功能模块页关闭任意模块后，对应的侧边栏页签、后台采样线程、定时器以及全局热键都会同步停用或注销。
- **动态快捷键录制**：所有全局热键均可在设置里直接按键录制，自带热键冲突检测，修改即刻生效，无需重启软件。


## 技术栈

- **语言与界面**：Rust + GPUI
- **系统底层**：原生 Win32 API（DXGI / PDH / Restart Manager / Layered Window / Global HotKey）
- **文件检索**：Everything SDK

## 安装与运行


### 从源码构建

环境要求：Windows 10 / 11、最新稳定版 Rust 工具链。
克隆项目到本地

```bash
cd WinNotch
cargo build --release
```


## License

感谢以下项目的支持：
* [**[163MusicLyrics](https://github.com/jitwxs/163MusicLyrics)**]
* [**[gpui](https://github.com/zed-industries/gpui)**]
* [**[gpui-kit](https://github.com/longbridge/gpui-kit)**]

本项目基于 [MIT](LICENSE) 协议开源。