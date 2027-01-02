# Wine Cellar

**基于 Wine 和 PocketNT 的 Windows 应用环境管理器。**

[English](README.md) · [简体中文](README.zh-CN.md)

`Linux 开发预览版` · `Flutter + Rust` · `GPL-3.0-only`

Wine Cellar 将 Windows 应用组织在独立的 **Bottle** 中。Wine Bottle 拥有自己的
Wine 前缀、运行器、图形组件与启动配置；PocketNT Bottle（Alpha）独立使用
Windows rootfs 与官方 PocketNT 运行器。创建时固定引擎，两个引擎不共享环境。
项目参考 Bottles 易于使用的
管理方式，致力于提供强大、稳定、可控的使用体验，同时避免将界面限定在某个
操作系统或特定运行器上。

优先完善 Linux，独立的平台后端为未来的 Android 和其他平台留出空间。

![Wine Cellar — Linux 端的单个 Bottle 管理页](docs/images/bottle-detail-zh.png)

*原生 Linux 开发版本，使用独立的测试数据运行。*

## 功能亮点

| | |
| :--- | :--- |
| **PocketNT 引擎（Linux Alpha）** | 独立下载或导入官方运行器、Windows rootfs、原生桌面与 EXE 启动、控制台测试和本地日志；Windows 初始化由上游界面交互完成。 |
| **Bottle 与程序管理** | 创建、复制和配置独立 Wine 前缀。发现已安装程序、保存快捷方式，并在同一个 Bottle 中并发运行多个兼容应用。 |
| **运行器与组件** | 使用系统 Wine，或安装经过校验的 WoW64/multilib Wine、DXVK、VKD3D-Proton 与 DXVK-NVAPI。支持多版本共存、显式切换、SHA-256 校验和下载断点续传。 |
| **启动控制** | Bottle 默认设置和单程序覆盖；支持 Wayland/X11、GPU 选择、同步机制、DLL 覆盖、环境变量、MangoHud、GameMode、Gamescope 以及可信启动命令。 |
| **会话管理** | 查看 Wine 日志、退出状态、受管理的 Linux 和 Windows 进程以及可用的 CPU/RAM 指标。支持恢复会话连接和显式处理异常中断。 |
| **工具与存储** | Winecfg、Windows 工具、盘符映射和字体管理。提供可移植备份、手动增量或写时复制快照、独立恢复以及其他存储库目录。 |
| **桌面集成** | 打开 EXE/MSI 文件、创建桌面入口，使用原生命令行。支持英文和简体中文切换。 |

**由用户掌握控制权。** 安装组件不会自动更改 Bottle 正在使用的版本。
普通运行器及图形设置切换不会默认创建快照。依赖可以手动安装，独立的
服务接口为未来扩展留下空间。

## 快速上手

反复测试不同预览版本时，可关闭所有管理器窗口，运行包内的
`./cleanup-test-data.sh`。工具会预览并经确认清理已识别的测试库（包括已登记的独立
存储目录），不跟随外部盘符映射。详见[离线测试数据清理](docs/TEST_DATA_RESET.md)。

当前为 **Linux x86-64 开发预览版**，尚未发布正式安装包。

1. 在系统中安装可用的 Wine 及其配套 wineserver，或通过 **组件** 页面
   安装托管运行器。
2. 创建一个 **Bottle**，打开详情，根据需要在 **启动设置** 中选择默认运行器。
3. 选择 **运行 EXE** 启动可信的 Windows 程序，也可以保存快捷方式。
4. 按需配置图形组件及启动选项；需要恢复点或可移植副本时，使用 **快照**
   和 **导出备份**。

第二种引擎可在 **Bottles → PocketNT · Alpha** 中使用，详见
[PocketNT Alpha 指南](docs/POCKETNT_ALPHA.md)，包含 Windows 初始化、授权及验证边界。

组件选择、版本切换、备份、Wine 工具及命令行示例见
[Linux 使用指南](docs/USER_GUIDE.md)（英文）。

## 本地构建

依赖：Flutter 3.50.4 / Dart 3.14.4、Rust（已验证 1.101.0，核心最低 1.89）、
Clang、CMake、Ninja、pkg-config、GTK 3 开发文件、liblzma 和 curl。
安装 MinGW-w64 x86-64 编译器可构建可选的 Windows 进程枚举助手。

从仓库根目录执行：

```sh
cd app
flutter pub get
flutter build linux --release
```

运行构建产物：

```sh
./build/linux/x64/release/bundle/wine_cellar
```

构建会包含 Rust 管理核心，请保持完整 bundle 目录。不需要系统级安装
Wine Cellar 或 root 权限。开发时也可使用 `flutter run -d linux`。

在仓库根目录执行 `scripts/check-linux.sh` 可检查和构建项目；
`scripts/package-linux.sh /absolute/new-output-directory` 可将已验证的
本地产物、源码及校验和打包。运行
`scripts/check-linux-package.py /absolute/output-directory` 可校验归档、
完整包内容并验证解包核心的独立重启。GitHub Actions 仅手动触发。

## 技术架构

```text
Flutter 界面 / 原生命令行
              │
          类型化客户端
              │
         Rust 共享核心
              │
          可替换服务接口
       ┌──────┴──────┐
    Linux 后端       未来的平台后端
       │             Android / macOS
  Wine · 显示 · 进程 · 存储
```

Wine Cellar 管理运行环境，而不是在 Flutter 中渲染 Windows 程序画面。
启动的程序显示在原生的独立窗口中。各平台的执行、显示、进程及存储实现与
Flutter 分离；依赖和组件提供方均可替换，不假设所有平台的行为完全一致。

| 目录 | 用途 |
| :--- | :--- |
| [`app/`](app/) | 自适应 Flutter 管理界面与语言资源 |
| [`core/`](core/) | Rust 领域模型、IPC、任务调度及平台实现 |
| [`catalog/`](catalog/) | 固定版本的组件清单 |
| [`scripts/`](scripts/) | 本地检查、打包与冒烟测试 |
| [`docs/`](docs/) | 使用指南、协议、审计及兼容性证据 |

## 项目现状与路线图

| 平台 | 状态 |
| :--- | :--- |
| **Linux x86-64** | 开发预览版，已实现并经过本地验证 |
| Linux ARM64 | 规划中；仍需验证运行器与主机兼容性 |
| Android ARM64 | 规划中；原生运行时、显示、输入与音频集成 |
| macOS | 未来探索 |

**当前重点：** Linux 正确性、兼容性和易用性。开发验证覆盖真实 Wine 与
X11/Wayland 执行、软件 Vulkan、核心 IPC 及存储恢复；本轮审计记录
93 项 Rust 测试和 46 项 Flutter 测试通过。物理 GPU、更广泛的 Windows
程序、Gamescope 和更多 Linux 发行版仍需持续实测。

Wine 前缀不是安全沙盒，请仅运行可信的 Windows 程序及显式选定的主机命令。

## 文档

- [Linux 使用指南](docs/USER_GUIDE.md)：实际配置与操作
- [架构设计](docs/ARCHITECTURE.md)：分层架构及平台服务
- [本地协议](docs/PROTOCOL.md)：类型化核心 API 与数据格式
- [组件下载](docs/COMPONENT_DOWNLOADS.md)：固定归档、版本及断点续传
- [依赖和安装器预览](docs/DEPENDENCY_INSTALLERS.md)：Bottles 清单与逐步手动安装
- [程序发现](docs/PROGRAM_DISCOVERY.md)：开始菜单快捷方式发现
- [开发验证](docs/DEVELOPMENT.md) 与 [Linux 兼容性](docs/LINUX_COMPATIBILITY.md)：测试证据和已知限制
- [代码审计](docs/AUDIT.md)：已复现的问题、修复与回归测试

## 许可证

Wine Cellar 源代码采用 [GPL-3.0-only](LICENSE) 许可证。
第三方 Wine 运行器、图形组件及依赖保留各自的许可证。
内置的 CJK 界面字体来自 Noto Sans CJK SC 的小型子集，采用
[SIL 开源字体许可证 1.1](app/assets/fonts/OFL.txt)。
