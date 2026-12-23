# Windows Startup Manager

一个用 Rust 和原生 Win32 控件编写的中文开机启动管理器。适用于 Windows 10/11 x64，单文件运行，无需安装或后台服务。

## 使用

从 [Windows 构建记录](https://github.com/zxdong262-apps/windows-startup-manager/actions/workflows/windows.yml) 中选择成功的构建，下载并解压 `windows-startup-manager-x64`，运行 `windows-startup-manager.exe`。下载构建产物需要登录 GitHub。

1. 输入名称或路径筛选，按 F5 重新扫描。
2. 选中一行，在下方查看或复制完整命令或启动文件路径。
3. 勾选程序名前的复选框启用，取消勾选禁用，也可选中后按空格切换。修改立即保存，无需二次确认。更改影响后续登录，不会终止正在运行的程序。要恢复，重新选中并启用该项。

程序始终要求管理员权限。从普通权限启动时，请按 Windows 提示完成提权。取消后程序不会启动。如果使用其他管理员账号授权，“当前用户”指该管理员账号。

## 覆盖范围

- 当前用户和本机的注册表 Run 项，包括本机 32 位视图。
- 当前用户和公共启动文件夹。快捷方式显示其文件路径。
- 不包含服务、计划任务、RunOnce 或打包应用的启动任务。

程序使用 Explorer 的 StartupApproved 二进制状态，保留原始 Run 命令和启动文件。没有状态记录时按启用显示，未知格式或无法读取的状态禁止切换。该格式属于 Windows 实现细节，系统版本、策略和程序自身的设置也可能影响实际启动行为。程序不保存独立配置。

## 开发

使用 Windows x64、稳定版 Rust 和对应的 C++ 链接工具。

```powershell
cargo test --locked
cargo build --release --locked
```

输出位于 `target/release/windows-startup-manager.exe`。单元测试使用模拟数据，不修改真实启动项。

[MIT License](LICENSE)
