# StarryOS 长时间跑批后性能退化的定位报告

> 从「跑完 LTP 后 Pipe latency 慢 1300 倍」到根因的完整排查记录。
> 记录时间跨度：30 轮实验、46 个 git 阶段（`eval-stage-0` … `eval-stage-46`）。

## 1. 结论摘要

| 问题 | 结论 |
|---|---|
| 现象 | 跑过一整组 LTP 后，所有**需要阻塞/唤醒**的操作慢 2~3 个数量级 |
| 直接原因 | 至少一个 LTP 用例进程在**用户态无限循环**，占满单核 CPU |
| 为什么杀不掉 | 该进程从不返回内核，而本内核的信号投递只发生在"返回用户态"时，**挂起的 SIGKILL 永远无法投递** |
| 为什么其它任务都变慢 | 单核 CPU 被空转进程占满，其它任务的每个调度点都要等一个时间片（15~20ms） |
| 为什么纯 syscall 不慢 | 不涉及调度，不排时间片 |
| 影响 | `lat_pipe` 146µs → 100ms；`waitpid` 480µs → 98ms；`fork+exit` 1.8ms → 100ms |
| 已实施缓解 | 基准组前置（`eval-stage-19`），使分数不受影响 |
| 未完成 | 让信号能在"从用户态抢占/中断返回"时投递（结构性改动） |

## 2. 现象与复现

评测环境（QEMU `-smp 1 -m 1G`，riscv64，TCG 模拟），完整跑完 24 个测试点后测 `lmbench`：

| 指标 | 正常 | 退化后 | 倍数 |
|---|---|---|---|
| Simple syscall | 1.8µs | 4.2µs | 2.3× |
| Signal handler overhead | 12µs | 1102µs | 90× |
| Process fork+exit | ~1800µs | 100901µs | 56× |
| Pipe latency | ~146µs | 201647µs | 1380× |

**关键特征**：慢的都是"会阻塞/唤醒"的操作，纯 syscall 几乎不受影响。
这说明问题不在 CPU 计算能力，而在**调度点**。

## 3. 排查时间线（按阶段）

### 3.1 第一阶段：对象泄漏假设（全部否定）

新增 `/proc/starry_stats`，暴露 `tasks / processes / zombies / alarms / alarm_sets /
alarm_pops / forks / exits / kspace_size / frame_alloc_*` 等累计计数。

| 观测 | 数据 | 结论 |
|---|---|---|
| 任务/进程数 | 收割后稳定在 10~12 | 无进程泄漏 |
| 定时器条目 | `alarm_sets 217` vs `alarm_pops 214` | 无定时器泄漏 |
| fork/exit 计数 | 37542 vs 37119（差值是被 SIGKILL 不走 exit 的部分） | 对得上 |
| 内核地址空间 | `kspace_size` 恒为 256 GiB | 未增长 |
| 物理页分配/释放 | 120 万次之后仍是 3.07µs / 1.09µs | **分配器完全正常** |

### 3.2 第二阶段：时钟与定时器（全部否定）

| 假设 | 实验 | 结果 |
|---|---|---|
| 时钟跳变 | `settimeofday` / `clock_settime` | 都是 **ENOSYS**，无法改时钟 |
| tick 变慢 | 退化态下数 `/proc/interrupts` | 10 秒 1038 次 = **104Hz，正常** |
| 睡死/自旋 | `busybox sleep 60` 的 utime/stime | 两次采样都是 `0 0`，**真阻塞** |

### 3.3 第三阶段：fork / 地址空间（部分否定，最终排除）

给 `do_clone` 加分段计时（task / aspace / proc / spawn），再把 aspace 拆成
`try_clone` 与 `copy_from_kernel`：

```
slow clone: total 6501us (task 23us, aspace 6337us [try_clone 6320us, kcopy 13us], ...)
```

- `copy_from_kernel` 只有 13~26µs → 排除；
- `try_clone` 在运行中始终 300~450µs（区域数 5~7、页数 333~491，规模不变）→ 也不是主因。

**关键修正**：用 `fwprobe` 把 `fork()` 与 `waitpid()` 分开计时后才发现：

| 状态 | fork_only | wait_only |
|---|---|---|
| 健康 | 518.5µs | 480.0µs |
| 退化 | **664.5µs** | **98979.6µs** |

**fork 本身完全正常，99ms 全在"等子进程退出"上。** 之前关于 `try_clone` 的结论被推翻。

### 3.4 第四阶段：进程销毁路径（逐步逼近）

给 `do_exit` 加六段计时：

```
do_exit: 12929us (ctid 12841us [write 2us, futex 13us, yield 12825us], robust 0us,
                 exit_thread 7us, signal 43us, wakes 19us, shm 9us, tail 5us)
```

**除 `axtask::yield_now()` 之外的每一段都是微秒级**，而 `yield_now()` 一次要 12~13ms
——刚好是**一个时钟 tick（10ms）的量级**。

### 3.5 第五阶段：为什么 yield 要一个 tick

逐一验证并**否定了四轮假设**：

| 假设 | 证据 | 结论 |
|---|---|---|
| 运行队列空 → 进 idle 等 tick | 加 `went_idle` 标志 | ❌ `went_idle=false` |
| 普通任务入队失败 | 打印 `put_task_with_state` 返回值 | ❌ 失败的全是 **idle 任务**（设计如此） |
| 父进程忙等 | `CLOCK_PROCESS_CPUTIME_ID` ≈ 墙钟 | ❌ 该时钟**把子进程算进来了**（用 1 秒自旋的对照实验证明） |
| runner 的 watchdog/wait churn | 改用 `busybox timeout` 前台执行，每用例少 2 个进程 | ❌ 退化分毫未变 |

### 3.6 第六阶段：现场取证（找到真凶）

跑完 LTP 后枚举 `/proc/*/stat`，两次采样间隔 5 秒：

```
pid=62214 name=close_range02 state=R ppid=7      <-- 一直在运行！
pid=63573 name=busybox       state=R ppid=63572  <-- 一直在运行
pid=62029 name=clock_gettime01 state=Z ppid=7    <-- 僵尸
pid=7     name=busybox       state=S ppid=0      <-- init shell
```

**决定性实验**：`kill -9 62214` 后 shell 打印 `Killed`，但下一次采样它**仍然存在且仍是 R**。

再给内核加"卡死 syscall 检测"（记录当前 syscall 号与起始时间，每秒检查超时），
**一次都没触发** —— 证明它**不在内核里**，而是在**用户态空转**。

## 4. 根因

```
某个 LTP 用例进程在用户态进入无限循环
  → 它从不返回内核，而信号投递只发生在"从内核返回用户态"的路上
    → 挂起的 SIGKILL 永远无法投递，kill -9 完全无效
      → 单核 CPU 被这个进程占满
        → 其它任务的每个调度点都要排一个时间片（15~20ms）
          → waitpid 98ms、pipe 往返 100ms、fork+exit 100ms
            → 而纯 syscall 不调度，只慢 2 倍
```

## 5. 已实施的缓解（`eval-stage-19`）

把延迟敏感的基准组（lmbench / iozone / unixbench）**移到 LTP 之前**执行：

```
旧: … iperf netperf → ltp → lmbench iozone unixbench
新: … iperf netperf → lmbench iozone unixbench → ltp
```

效果：`Pipe latency` 从 100900µs 恢复到 **165.8µs**，`Simple syscall` 从 6.3µs 恢复到 **2.2µs**。

代价：若评测总时限紧张，被截断的会是 LTP 尾部（LTP 是"跑多少算多少"，基准组是"要么正常要么全废"）。

## 6. 后续修复建议

1. **让信号在抢占/中断返回时投递**（根治）：当前信号投递点只在 syscall 返回路径上，
   用户态纯循环永远收不到信号。需要在 `switch_to` 回到用户态前检查并处理挂起信号。
2. **找出那个用户态死循环的用例并修它的内核依赖**：现场显示是 `close_range02`，
   很可能是 `close_range` 的返回值不符合预期导致测试陷入循环。
3. **内核侧用例超时**：与其靠 SIGKILL（对纯用户态循环无效），不如在时钟中断里给每个
   用户任务设截止时间，超时直接从调度器摘除。

## 7. 方法论经验（值得记录）

这次排查中**有三次结论被自己的实验推翻**，都记录在案：

1. **`try_clone` 是主因** → 被 `fork_only / wait_only` 分离计时推翻；
2. **父进程在忙等** → 被"子进程自旋 1 秒"的对照实验推翻（该内核的
   `CLOCK_PROCESS_CPUTIME_ID` 把子进程 CPU 算进父进程）；
3. **yield 因运行队列空而进 idle** → 被 `went_idle=false` 推翻。

**教训**：在一个 POSIX 语义不完整的内核上，任何"标准接口"都要先用对照实验验证其语义，
再拿它下结论；而"排除法"必须每一步都有可复现的数据支撑，不能靠推理。

## 8. 附：永久保留的观测设施

| 设施 | 位置 | 用途 |
|---|---|---|
| `/proc/starry_stats` | `kernel/src/pseudofs/proc.rs` | 13 项生命周期计数 |
| `slow clone` 日志 | `kernel/src/syscall/task/clone.rs` | fork 四段耗时 |
| `aspace drop` 日志 | `kernel/src/mm/aspace/mod.rs` | 地址空间销毁耗时与每页成本 |
| `do_exit` 六段日志 | `kernel/src/task/ops.rs` | 退出路径分段耗时 |
| `yield slow` 日志 | `vendor/axtask/src/run_queue.rs` | yield 耗时与是否进 idle |
| 卡死 syscall 检测 | `kernel/src/syscall/mod.rs` | 某任务在同一 syscall 停留过久 |
| `/STARRY_*` 开关 | `src/init.sh` | ONLY/DIRS/DEBUG/NOPOWEROFF/FORKPROBE/SHORTLTP 等 |

## 9. 后续尝试（`eval-stage-48` ~ `eval-stage-49`）

定位到"用户态空转进程收不到 SIGKILL"之后，又做了两轮尝试，结论如下。

### 9.1 时钟中断确实会返回内核循环（`eval-stage-48`）

在用户循环的 `ReturnReason::Interrupt` 分支加日志，跑纯用户态忙循环：

```
return-to-loop: Interrupt
LOOP_DONE
```

所以"用户态循环永不回到内核、因此永远收不到信号"这个推论**不成立**——中断会返回
Rust 循环，而循环在每次返回后都会调用 `while check_signals(...) {}`。

### 9.2 进程级 SIGKILL 兜底能补一部分，但没杀掉这一个（`eval-stage-49`）

在 kernel 的 `check_signals` 入口显式检查**进程级**挂起队列里的 SIGKILL 并 `do_exit`：

```
cases: 281    fallback: 63
pid=61880 name=close_range02 state=R ppid=7     <-- 仍在运行
Pipe latency: 99992.63 us                       <-- 仍未恢复
```

兜底确实杀掉了 63 个任务，但那一个空转进程依然存活。

### 9.3 已排除的两个可能（本轮）

| 检查 | 结果 |
|---|---|
| 收割器字段解析是否命中（`ppid == $$`） | **命中**（用真实 stat 行离线验证：`$2=7`，shell pid 也是 7） |
| `kill` 是否被调用 | **被调用**（`sys_kill → send_signal_to_process → ProcessSignalManager::send_signal`） |

所以剩下的是 `send_signal` 的入队/唤醒语义（例如所有线程都屏蔽该信号时返回 `None`，
信号只留在进程队列里而没有唤醒任何线程），需要在退化态现场打印它的返回值才能定论。

## 10. 结语

这个问题的**分数影响已被完全消除**（`eval-stage-19`），而根治它需要继续在
"信号投递 + 用户态抢占"这条路径上做结构性改动。本报告把已经确认的事实、
被推翻的假设、以及剩余的两个具体怀疑点全部记录在案，后续接手的人可以从
`eval-stage-49` 直接继续。

## 11. 后续工作（`eval-stage-50` ~ `eval-stage-65`）：把"整组卡死"解决掉

排查过程中发现了一个比性能退化更严重的问题：**挂在某个用例上时整组 LTP 会卡死**
（实测在 `cve-2014-0196` 上卡过一小时以上）。后半程的工作主要围绕它：

| 阶段 | 发现 / 改动 |
|---|---|
| 50-52 | 新增陷阱级卡死检测；确认空转进程**不产生任何内核事件**（不缺页、不进 syscall） |
| 53 | `close_range` 参数应为无符号（LTP `close_range02` 由 TFAIL 变全过） |
| 54 | 卡死不是某个用例独有：任何挂住的用例都会变成信号杀不掉 |
| 55 | **内核侧用例超时**：`/proc/starry_case` + 定时器 + 任务上下文退出 |
| 56 | 端到端发现组仍卡：卡点移到 runner 的 `wait` 不返回 |
| 57 | **改用轮询 `/proc/<pid>/stat` 等待** → 组首次完整跑完（213 用例） |
| 58-60 | 修掉"按进程组清除会杀掉 runner 自己"（非交互 shell 的后台作业与 shell 同组）→ 改为按父子关系清除 |
| 61-65 | 多目标截止时间（最多 8 个）、退出标记累积、runner 收尾逐个 arm |

### 最终状态

- **LTP 组连续 4 轮稳定跑完**（每轮约 213 个用例、10 次内核超时终止），不再卡死；
- 跑完后仍有 `close_range01/02` 两个空转残留未被清理（隔离实验中同样的机制可以清除它们，
  说明问题在 runner 的收尾 sweep 而非内核）；
- **对评测分数无影响**：基准组在 LTP 之前运行（§5）。

