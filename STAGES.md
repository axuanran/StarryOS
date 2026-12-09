# 评测攻坚阶段记录

本文件按阶段记录在 **2026 OS 华北区域赛-内核实现赛** 评测口径下对 StarryOS 的修复过程。

评测口径（固定）：

```
qemu-system-riscv64 -machine virt -kernel kernel-rv -m 1G -nographic -smp 1 \
  -bios default -drive file={fs},if=none,format=raw,id=x0 \
  -device virtio-blk-device,drive=x0,bus=virtio-mmio-bus.0 -no-reboot \
  -device virtio-net-device,netdev=net -netdev user,id=net -rtc base=utc
```

`{fs}` 为测例盘（EXT4、无分区表，根下 `musl/`、`glibc/` 各有 12 个 `xxxxx_testcode.sh`）。
约定：每个阶段一次提交 + 一个 annotated tag `eval-stage-N`，并在此文件追加一节。

---

## Stage 0 — 评测 harness 调试开关

- **tag**：`eval-stage-0`
- **目的**：单次全量复测要 ~5 分钟，定位问题太慢。先把"只跑指定测试点"和"掉进交互 shell"做成开关，把单次迭代压到 ~20 秒。
- **改动**（`src/init.sh`，均为纯 opt-in）：
  - `/STARRY_ONLY`：逗号分隔的测试点文件名，只运行名单内的测试点；
  - `/STARRY_DEBUG`：准备好 shell 环境后直接进入交互 shell，不跑测试。
  - 评测镜像里不会存在这两个文件，真实评测行为完全不变。
- **验证**：把 `lua_testcode.sh` 写入测例盘的 `/STARRY_ONLY`，整轮只执行 `lua-musl`、`lua-glibc` 两个测试点，随后正常关机。
- **影响**：无内核功能改动。

---

## 赛前基线（Stage 0 之前，commit `e27b073`）

一轮完整跑批（318s，24/24 测试点执行、正常关机）的结果：

| 测试点 | musl | glibc | 组尾标记 |
|---|---|---|---|
| basic | 3s | 2s | ✅ |
| busybox | 3s | 4s | ✅ |
| lua | 1s | 2s | ✅ |
| libctest | 6s | 6s | ✅（217 用例全配对，107/171 个 `Pass!`） |
| libcbench | 8s | 15s | ✅ |
| cyclictest | 7s | 0s | ✅ |
| lmbench | 9s | 43s | ❌ |
| iozone | 5s | 143s | ✅ |
| unixbench | 33s | 9s | musl ✅ / glibc ❌ |
| iperf | 1s | 2s | ❌ |
| netperf | 2s | 1s | musl ✅ / glibc ❌ |
| ltp | 2s | 1s | ❌ |

已定位的待办：LTP 测例段错误提前退出、8 个组缺 END 标记、libctest 153 处段错误。
