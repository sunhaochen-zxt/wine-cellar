# Wine Cellar

[English](README.md)

Wine Cellar 是一个开源的跨平台 Wine 管理器，采用 GPL-3.0-only 许可证。
当前重点完善 Linux x86-64 端；Android ARM64 和 macOS 尚未达到可用状态。
不依赖特定运行器品牌，也不要求 root。Flutter 界面与 Rust 核心分离。

## 当前 Linux 开发预览版

- **Bottles**：独立 Wine 前缀。点击 Bottle 进入管理页，在同一 Bottle 内管理
  多个程序、启动设置、运行器、图形组件、盘符与字体、Wine 工具以及备份。
- **程序库**：汇总已保存的快捷方式，支持发现开始菜单中的程序、显式参数、
  单程序环境变量与 DLL 覆盖，以及在独立窗口并发启动。
- **组件**：标准 glibc WoW64/multilib Wine、本地运行器导入、DXVK、
  VKD3D-Proton 与 DXVK-NVAPI。各版本独立存储，校验 SHA-256；
  下载支持暂停、继续及显式检查更新，不自动安装或切换。
- **会话**：Wine 原始日志、退出状态、进程与资源信息、明确停止及异常中断恢复。
- **存储**：手动快照、增量快照、可选严格写时复制、完整备份、配置导入导出、
  复制 Bottle 与独立库目录。普通复制支持 reflink 并安全回退。
- **语言**：英文与简体中文；默认跟随系统，可在设置中切换并记住选择。
  原始程序名、路径、参数及日志不翻译。

## 使用与配置

1. 通过系统包管理器安装可用的 Wine 与对应 wineserver，或从组件页面
   安装一个已验证的托管 Wine 运行器。
2. 在 **Bottles** 新建 Bottle，点开详情。通过 **启动设置** 为未绑定的
   Bottle 选择默认运行器，或者在运行 EXE 时直接选择。
3. 首次使用托管 Wine 初始化新前缀后，前缀绑定该版本；已保存的快捷方式
   跟随此绑定。要更换托管 Wine，请停止 Bottle 后显式切换；
   不自动创建完整快照。可选隔离迁移与恢复位于快照页面。
4. 选择 **运行 EXE** 并输入可信的本地可执行文件路径；可以运行或保存
   快捷方式。程序独立显示，不在 Flutter 中渲染 Windows 画面。
5. 在 **配置** 中选择图形组件、同步和性能选项；在 **工具** 中打开
   Winecfg、注册表编辑器、MSI 安装器等。依赖自行安装，暂不做自动依赖管理。

备份、删除和其他存储操作均为显式操作。备份应放在所有 Cellar 库的内部
管理目录之外。快照不会复制外部盘符中的文件，恢复时保留旧前缀的恢复副本。
增量快照在删除基准后仍可独立恢复，但创建时可能需要完整副本的临时空间。

## 构建

请参考 [英文 README 的 Linux 开发环境](README.md#develop-on-linux-x86-64)。
使用 Flutter、Rust、GTK 开发包、CMake、Ninja、Clang；可选 MinGW-w64
构建 Windows 进程枚举助手。

```sh
cd app
flutter pub get
flutter build linux --release
```

本地构建产物位于 `app/build/linux/x64/release/bundle/`。目前未发布正式安装包。
仓库的 GitHub Actions 默认为手动触发；日常回归在本地运行
`scripts/check-linux.sh`。可通过 `scripts/package-linux.sh` 生成本地测试包。

## 兼容性与限制

已进行 Linux 虚拟机、真实 Wine、软件 Vulkan 和大量 Rust/Flutter 自动测试。
这不意味着所有 Linux 发行版、物理 GPU、Windows 应用及 Gamescope 场景均已验证。
详细证据见 [开发验证](docs/DEVELOPMENT.md)、[代码审计](docs/AUDIT.md) 和 [Linux 兼容性](docs/LINUX_COMPATIBILITY.md)。
Wine 前缀不等于安全沙盒，运行的 Windows 程序及显式主机命令可能访问用户资源。

架构及扩展接口：[架构](docs/ARCHITECTURE.md) · [协议](docs/PROTOCOL.md) ·
[组件下载](docs/COMPONENT_DOWNLOADS.md)。项目源码为 GPL-3.0-only；
第三方运行器、组件和 UI 字体各自遵循相应许可证。
