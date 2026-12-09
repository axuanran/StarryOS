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

## Stage 1 — LTP：从"跑两个用例就整机关机"到正常推进

- **tag**：`eval-stage-1`
- **现象**：`ltp-musl` / `ltp-glibc` 各只跑 1~2 个用例（2s 内结束），没有 END 标记，随后
  内核日志出现 `Init process exited with code: 0`，整机被关机，同一轮里后续测试点全部丢失。

诊断分三步，每步都是独立的内核/兼容性缺陷：

1. **LTP 二进制根本没执行起来（段错误 = 缺 loader）**
   `ltp/testcases/bin/*` 的 PT_INTERP 是 `/lib/ld-musl-riscv64.so.1`（musl），而之前的
   `prepare_libs` 只按文件名把 `musl/lib/*`、`glibc/lib/*` 链进 `/lib`，没有任何文件叫
   `ld-musl-riscv64.so.1`。musl 的 `libc.so` 本身就是动态装载器，所以补上
   `ld-musl-riscv64.so.1`（以及 `-lp64d` 变体）→ `/musl/lib/libc.so` 的链接后，
   `abs01` 立刻从段错误变成 3 个 TPASS、`abort01` 也能正常跑完。

2. **LTP 的信号把 init 线程打死（整机关机）**
   `kill` 日志显示 LTP 的子进程向 pid 7 发 SIGUSR1，而 pid 7 正是 init 进程（PID 2）的主线程
   tid；默认动作是终止，于是 init 进程消失，内核按 "init 退出即关机" 的逻辑直接 poweroff。
   处理：在 `init.sh` 顶部 `trap '' USR1 USR2`，让 init shell 忽略这两个信号。

3. **`wait $pid` 不可靠，watchdog 方案无效**
   前台实测 `sleep` 正常，但把测试点放到后台再 `wait "$test_pid"` 会立刻返回（等待并没有真的
   阻塞），于是 watchdog 还没到点就被 `kill`，测试点被"秒杀"，`kill -9` 甚至打到了测试 shell
   上。之前一轮里那些"看起来正常"的时长是巧合。处理：测试点改回**前台串行执行**；
   LTP 已经是最后一个测试点，单个组卡住不会连带其它组。

- **结果**（单跑 `ltp_testcode.sh`，100s 采样）：
  - 修复前：`musl` 2 个用例、`glibc` 2 个用例，整机中途关机；
  - 修复后：100s 内已经推进 107 个用例（`abort01`、`abs01`、`accept*`、`cgroup_*` …），
    `abort01` 有 TPASS，不再关机。
- **遗留**：LTP 全量 2822 个用例，按 ~0.9s/用例 估计单套约 40 分钟，两套约 80 分钟，
  评测总时限未知；LTP 排在最后，即使被截断也不影响其它组计分。

---
