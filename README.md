# StarryOS · 2026 操作系统设计赛（内核实现赛道）

参赛队 **T2026101149913415** 的作品仓库。基于 StarryOS 增量开发，目标平台 QEMU RISC-V 64
（`virt`），评测入口为根目录 `make all`。

## 一、基础版本声明

| 项 | 内容 |
|---|---|
| 基础版本 | **StarryOS**（上游 `Starry-OS/Starry`，Apache License 2.0） |
| 历史保留 | 本仓库保留上游完整 git 历史，增量工作以 `stage*` 提交叠加在其后 |
| 上游条目 | 见 `LICENSE`、`NOTICE`（原始贡献者署名保留） |
| 第三方依赖 | `vendor-deps/` 为 crates.io 依赖的 vendored 源码（各自保留原始许可证与校验文件）；`vendor/` 为上游 patch 的三份 crate |
| 本队增量 | 测试执行器、内核侧用例截止时间、可观测性接口、若干内核缺陷与并发修复、构建与评测适配 |

增量的逐项说明见 [docs/设计方案.md](docs/设计方案.md)，逐阶段的定位与前后对比见
[STAGES.md](STAGES.md)。

## 二、构建

评测入口：

```sh
make all        # 产出 ELF 格式的 kernel-rv
```

### 构建约束（均已在官方镜像 `zhouzhouyi/os-contest:20260510` 内实测）

- **无需联网**：依赖全部 vendored 到 `vendor-deps/`；cargo 的源配置放在可见文件
  `cargo-config.toml`，由 Makefile 在构建前还原成 `.cargo/config.toml`
  （评测端会删掉点开头的文件与目录）；
- **无需现场安装工具**：`OBJCOPY` 指向 Rust 工具链自带副本；平台配置
  `platconfig-riscv64-qemu-virt.toml` 随仓库提供；`axconfig-gen` 从 `vendor-deps` 离线编译；
- **工具链零下载**：`rust-toolchain.toml` pin 到评测镜像预装的 `nightly-2025-05-20`；
- **可 clone 到任意目录名**：产物名取自目录名（`APP_NAME`），不再硬编码；
- 冷构建约 26 秒（8 核）。

### 其他入口

```sh
make help       # 查看本地启动、调试与清理入口（若可用）
make clean      # 清理构建产物
```

## 三、运行（与评测机一致的命令行）

```sh
qemu-system-riscv64 -machine virt -kernel kernel-rv -m 1G -nographic -smp 1 \
  -bios default \
  -drive file=sdcard-rv.img,if=none,format=raw,id=x0 \
  -device virtio-blk-device,drive=x0,bus=virtio-mmio-bus.0 -no-reboot \
  -device virtio-net-device,netdev=net -netdev user,id=net \
  -rtc base=utc
```

内核启动后主动扫描磁盘（`/musl`、`/glibc` 下的 `*_testcode.sh`），串行执行，按官方格式
输出 `#### OS COMP TEST GROUP START/END <name> ####`，全部结束后主动关机。

## 四、目录结构

```
.
├── Makefile                 # 评测入口：make all -> kernel-rv
├── cargo-config.toml        # cargo 源配置（可见文件，构建时还原为 .cargo/config.toml）
├── platconfig-riscv64-qemu-virt.toml   # 平台配置（免去 cargo axplat）
├── rust-toolchain.toml      # pin 到评测镜像预装的 nightly
├── src/init.sh              # 扫盘执行器：分组标记、预算、看门狗、关机
├── kernel/                  # 内核（starry-kernel）
├── make/                    # 构建脚本
├── vendor/                  # 上游 patch 的 crate（axtask 等）
├── vendor-deps/             # 全量 vendored 依赖
├── docs/                    # 设计方案、AI 使用说明、性能排查报告
└── STAGES.md                # 各阶段的现象/定位/改动/前后对比
```

## 五、已实现能力与实测数据

| 项 | 结果 |
|---|---|
| 测试点闭合 | **24 / 24**（musl + glibc 各 12 组，全部输出 START/END） |
| LTP | 单组 400 用例 / **717 TPASS**（15 s 单用例超时） |
| 内核崩溃 | 0 |
| 关机 | 主动关机，评测端可正常读到结束 |
| `Pipe latency` | **184.97 µs**（修复前 199 984 µs） |
| `Process fork+exit` | **1837.66 µs**（修复前 100 901 µs） |

## 六、文档

| 文件 | 内容 |
|---|---|
| [docs/设计方案.md](docs/设计方案.md) | 系统架构、关键设计、增量贡献、验证方法 |
| [docs/AI工具使用说明.md](docs/AI工具使用说明.md) | AI 工具使用披露（赛方要求） |
| [STAGES.md](STAGES.md) | 阶段性开发记录（87 个阶段） |
| [docs/performance-investigation.md](docs/performance-investigation.md) | 性能退化排查全过程 |
| [docs/答辩提纲.md](docs/答辩提纲.md) | 汇报幻灯片提纲 |

## 七、开源协议

- **源代码**：Apache License 2.0，见 [LICENSE](LICENSE) 与 [NOTICE](NOTICE)。
- **技术文档与答辩材料**：CC-BY-SA 4.0。
- 复制的第三方代码均在源文件处注明来源；`vendor-deps/` 保留各 crate 原始许可证。
