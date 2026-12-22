# ESurfingDialer-Windows

基于纯 Rust（`eframe` / `egui`）编写的 Windows **天翼校园网（中国电信 ESurfing）**自动认证客户端，零 WebView2 / OpenSSL 依赖。

> **适用范围**：适用于使用天翼校园网（天翼客户端 CCTP 认证）的高校；可选的 H3C 网页 Portal 自动登录目前仅针对五邑大学适配。本项目为独立第三方开源实现，与中国电信及任何高校均无隶属或官方合作关系。

## 上游核心依赖

本仓库通过 Cargo 路径依赖复用上游共享核心仓库：

- `esurfing-core`：[ESurfingDialer-Core](https://github.com/xiongyuanjiu-sudo/ESurfingDialer-Core) / [Gitee](https://gitee.com/xiong-yuanjiu/ESurfingDialer-Core)（本地路径 `../ESurfingDialer-Core`，统一维护 9 种 CCTP 加密算法、协议状态与解析、核心数据模型与跨端测试向量）

同生态兄弟仓库：[ESurfingDialer-Android-HyperOS4](https://gitee.com/xiong-yuanjiu/esurfing-dialer-android-hyper-os4)（Android）、[ESurfingDialer-OpenWrt](https://gitee.com/xiong-yuanjiu/ESurfingDialer-OpenWrt)（OpenWrt / ImmortalWrt 路由器）。

请确保 `ESurfingDialer-Core` 与本仓库位于同一父目录下（或将 `Cargo.toml` 中的 `path` 改为 Gitee Git 依赖）：

```toml
esurfing-core = { git = "https://gitee.com/xiong-yuanjiu/ESurfingDialer-Core.git", branch = "main" }
```

## 主要功能

- 完整支持天翼校园网 CCTP 认证与可选 H3C Portal 自动登录（含五邑大学预设）。
- Windows 原生 DPAPI 加密保存账号与会话，支持重启无感恢复。
- 系统级网卡变更即时回调（`NotifyIpInterfaceChange`）与电源唤醒广播（`WM_POWERBROADCAST`）。
- 被踢下线探测、心跳中断、退避重试与 Windows 原生系统通知提醒。
- HyperOS 4 Liquid Glass + Win11 Fluent 风格无边框圆角桌面 UI 与系统托盘驻留。
- 一键更换公网 IP：首页「更换 IP」按钮释放并重新获取当前网卡 DHCP 租约（`IpReleaseAddress`/`IpRenewAddress`，非管理员时自动请求 UAC 提权运行 `--renew-dhcp` 辅助进程），30 秒冷却；拿到新 IP 后自动重新认证。

## 构建与测试

```powershell
cargo test
cargo build --release
```

输出二进制位于 `target/release/ESurfingDialer.exe`。

## 开源协议

MIT License
