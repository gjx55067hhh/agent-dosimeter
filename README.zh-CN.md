# Agent Dosimeter（智能体剂量计）

<p align="center"><img src="assets/banner.png" alt="Agent Dosimeter" width="100%"></p>

**面向长会话智能体的上下文健康控制面：测量 → 诊断 → 调优 → 换新。**

[English](README.md)

长会话会慢慢变差。注入的规则文件越写越长，中间的规则就不再被读到；交接记录、工具回执和摘要把用户自己的话挤到一边，回复也变得又短又防御。Agent Dosimeter 把这些失效模式变成有固定阈值、有稳定退出码的度量，并且把唯一能机械修复的问题修掉：注入文件超限时，把长条目下沉到按日期命名的归档，原地只留一行带指针的短条目。

它是一个 Rust 单二进制程序。输入是从任意智能体运行时导出的普通文件，不联网，只有显式加 `--fix` 时才写文件。

## 能检查什么

| 方面 | 命令 | 作用 |
|---|---|---|
| 会话 IQ | `iq [FILE \| -] [--demo [clean]] [--json] [--strict]` | 一条命令给单个会话打 0–100 的上下文健康分，附档位、信号/噪声拆解、主要扣分项和修复建议。 |
| 注入预算 | `budget` | `dosimeter.toml` 中配置的每个注入槽位（数量不限）各有字节预算，另有总量上限。单个槽位超限即 FAIL，不会被总量掩盖。 |
| 注入守卫 | `inject --check` / `inject --fix` | 规划下沉；`--fix` 执行下沉。先备份，写后回读验证，失败回滚。 |
| 会话剂量 | `dose FILE` | 文件大小 + 提交哈希代数 + 编排轮次 → 正常 / 预警 / 建议换新。不会自动换新。 |
| 组成分 | `score FILE` | 七个维度的 0–100 分（占用、信号占比、过程噪声、工具占比、短应答、重复、压缩次数）和五个档位。 |
| 防御性健康 | `health FILE` | 每个会话给出 healthy / watch / defensive_risk。 |
| 回复质量 | `reply-quality --export FILE` | 短应答率和回复长度中位数。导出缺失或为空即失败。 |
| 技能真读 | `skill-reads` | 关键技能零读取即 FAIL；导出过期或缺失为 WARN。 |
| 派工用量 | `usage` | 池分布、非子代理占比、在途时长、周期中位数。账本事件按 id 折叠。 |
| 左移审计 | `shift-left` | 一次跑九项检查。 |
| 夜间对账 | `nightly [--fix]` | 注入、到期队列、漂移台账、账本沉默、断链、陈旧主题。默认只读；`--fix` 才做低风险白名单修复并追加历史。 |
| 看板 | `dashboard [--html FILE] [--only a,b]` | 只读汇总，可选无脚本静态 HTML。 |
| 本地工作台 | `serve [--bind 127.0.0.1] [--port 8765]` | 离线交互界面（仅回环）：score / health / gates / RSI / weekly / half-life / dashboard / 历史趋势 / budget·shift-left·usage。工作区只读。只接受唯一一个 `Host` 为 `127.0.0.1`、`localhost` 或 `[::1]`（可带端口）的请求；其他、缺失或重复的 `Host` 返回 403，跨站 POST（外来 `Origin`）返回 403。 |
| 四道门 | `gates FILE` | 审计 / 意图 / 知识 / 输出门台账。只靠文字约束的规则会标为“未强制”。 |
| RSI | `rsi FILE` | 五站闭环指标、复发、30 天关闭规则。 |
| 周优化 | `weekly FILE` | 合规率、复发率、关闭率、周环比。 |
| 实验 | `experiment analyze FILE` | 上下文变蠢实验的条件 × 探针均值和固定种子的 bootstrap 置信区间。`experiment prompts` 离线重建提示词。 |
| 半衰期 | `halflife FILE` | 健康序列的指数拟合：半衰期、趋势、复发间隔。 |

半衰期的输入格式不同：命令行 `halflife FILE` 读取 `{"t_hours": .., "value": ..}` 样本组成的 JSON 数组，或对象 `{"samples": [...], "flags": [[hours, flag], ...]}`，阈值由 `--threshold` 给出；工作台 `POST /api/halflife` 则要求 `{"series": [...], "threshold": ..}`。因此命令行输入文件不能直接作为工作台请求体，反之亦然。

## 诚实边界

- 从源报告重建的组成分是近似值，不是逐会话的比特级复现。
- 更强模型实验缺少原始逐行导出；依赖这些行的分析不作宣称。
- 无 Python 绑定：以 JSON 输出与退出码作为集成面。
- 源夜间任务的内网看门狗未移植；本工具不发起网络请求。
- 配置路径必须是相对路径且不得越出工作区根；经符号链接写到根外会被拒绝。
- `gates` 在没有 turn 证据时为 WARN「unreviewed」（退出码 1），绝不会 PASS。
- 与 Python 源的对照测试默认 `#[ignore]`；需设置
  `AGENT_DOSIMETER_PY_GUARD` 后以 `cargo test -- --ignored` 运行。

## 安装

需要 Rust 1.85 或更高版本。

```bash
cargo install --path .        # 从源码目录安装
# cargo install agent-dosimeter   # 发布到 crates.io 之后可用
agent-dosimeter --version
```

## 快速开始：离线演示

演示会生成一个合成工作区（没有真实数据、没有密钥），并对它跑完所有命令。

```bash
agent-dosimeter demo --out ./demo-out
cat demo-out/demo-output.txt
```

用浏览器打开 `demo-out/report.html` 查看看板。

<p align="center"><img src="assets/dashboard-preview.png" alt="合成演示的看板" width="90%"></p>

交互式工作台（`agent-dosimeter --root demo-out serve`，仅回环）：

<p align="center"><img src="assets/workbench-preview.png" alt="本地交互式工作台" width="90%"></p>

在合成演示里，注入守卫把 MEMORY 从 45,650 B 降到 23,201 B，注入槽位预算（默认的 10 槽参考模板）从 FAIL 变为 PASS：

<p align="center"><img src="assets/chart-injection-budgets.png" alt="守卫前后的注入槽位大小（合成演示）" width="90%"></p>

## 用在自己的工作区

```bash
cd my-agent-workspace
agent-dosimeter init                 # 写出默认参考槽位和阈值的 dosimeter.toml
agent-dosimeter budget
agent-dosimeter inject --check       # 只读规划
agent-dosimeter inject --fix         # 备份、下沉、验证，失败则回滚
agent-dosimeter dashboard --html report.html
```

路径和阈值都在 `dosimeter.toml` 里配置。槽位路径必须是相对路径，且不能包含 `..`。
基于会话记录的命令读取导出的 JSON，格式可以参考演示生成的 `demo-out/inputs/` 文件。

### 注入槽位由你自己定义

`dosimeter.toml` 是与框架无关、由用户自定义的槽位预算格式。不同智能体框架注入的文件数量和方式都不一样，所以你可以为自己的运行时声明任意数量的注入槽位（1、3、5、10、N 个）和任意相对路径：Claude Code（`CLAUDE.md`、规则和记忆文件）、Codex（`AGENTS.md`）、OpenCode、OpenClaw 或自定义智能体都可以。`init` 写出的内置 10 槽布局只是一个默认参考模板，不是固定要求。`budget`、`inject`、`nightly`、`shift-left` 和 `dashboard` 都会按你配置的槽位工作。

一个三槽位的编码智能体示例（另见 `examples/dosimeter.custom-slots.toml`）：

```toml
nightly_injection = ["CLAUDE.md", "AGENTS.md", "MEMORY.md"]

[thresholds]
total_budget_bytes = 49152

[[slots]]
name = "instructions"
path = "CLAUDE.md"
budget_bytes = 16384

[[slots]]
name = "agent-rules"
path = "AGENTS.md"
budget_bytes = 16384

[[slots]]
name = "memory"
path = "MEMORY.md"
budget_bytes = 16384
sink_archive = "memory/topics"
```

默认参考模板有十个槽位：AGENTS、SOUL、TOOLS、IDENTITY、USER、MEMORY、PROACTIVE、people 索引、groups 索引和 ALIGNMENT（总量 105 KiB）。完整文件见 `evidence/demo-outputs/dosimeter.toml`。

## 会话 IQ：一条命令测一个会话

```bash
agent-dosimeter iq --demo                 # 内置的退化样本，无需准备
agent-dosimeter iq --demo clean           # 内置的干净样本
agent-dosimeter iq session.jsonl          # 自动识别输入格式
agent-dosimeter iq session.md
cat session.jsonl | agent-dosimeter iq -  # 从标准输入读取
agent-dosimeter iq session.jsonl --json   # 结构化输出
agent-dosimeter iq session.jsonl --strict # 档位不是 healthy 时退出码为 1
```

`iq` 输出 `Session IQ: XX% (XX.X / 100)`，附档位（Healthy、Watch、Degraded、Defensive Risk、Critical）、信号/噪声拆解（相对 `--window-chars` 的窗口占用，默认 200,000；用户信号占比、过程噪声、工具输出占比、短应答率、重复占比、压缩次数）、按扣分多少排序的主要扣分项，以及具体建议。

自动识别的输入（全部在本地只读处理）：

- 原生组成快照 JSON（`score` 的输入，含 `items`）。IQ 分与 `score` 的结果完全一致。
- 原生防御性健康汇总（`health` 的输入）。这类输入没有组成条目，IQ 分是基于四个健康汇总指标的指数，档位不会好于健康判定。
- 常见智能体运行时的 JSON 或 JSONL 消息记录：Claude Code JSONL、Codex rollout JSONL、OpenCode 风格的 `info`/`parts` 记录，以及 OpenAI/Anthropic 聊天数组或 `{"messages": [...]}` 对象，包括 `tool_use` / `tool_result` 块和压缩标记。
- 纯 Markdown 或文本会话记录，带 `## User`、`**Assistant:**` 或 `User:` 这样的轮次标题；围栏代码块计为工具输出。

退出码：不加 `--strict` 时，只要成功给出结果就退出 0，与档位无关。加 `--strict` 时，只有 Healthy 档退出 0，Watch、Degraded、Defensive Risk、Critical 退出 1。输入错误（文件不存在、输入为空、JSON/JSONL 格式错误、`--window-chars 0`）退出 1。会话 IQ 衡量的是上下文健康度，不是模型智能。

任意命令加 `--json` 即可输出机器可读结果。

## 退出码

| 代码 | 含义 |
|---|---|
| 0 | 正常 |
| 1 | 用法或配置错误 |
| 2 | 某道门失败或触发告警（clap 的用法错误也返回 2） |
| 3 | 写入错误或已回滚 |

## 性能

在本机测量，各 9 次取中位数，包含进程启动时间，使用相同的合成样本（详见 `evidence/benchmark.json`）：

| 场景 | Python 源守卫 | Rust CLI |
|---|---|---|
| check，45 KB 记忆文件 | 29.1 ms | 2.0 ms |
| fix，45 KB 记忆文件 | 30.9 ms | 3.1 ms |
| fix，3.4 MB 记忆文件 | 306.9 ms | 398.2 ms |

在真实大小的槽位上，Rust CLI 大约快 10–15 倍。在 3.4 MB 的文件上它比 Python 慢：两种实现的大部分时间都花在归档去重和回读验证上，这两步要把每个原文行当作子串去搜索，而这些又长又相似的行在 Rust 里搜得更慢。两者输出完全一致。

<p align="center"><img src="assets/chart-benchmark.png" alt="注入守卫耗时对比" width="85%"></p>

## 实验观测数据

交接的结果文件里有一次弱受试模型运行的 37 条已评分记录：smart n=14 均值 10.00，dumb n=15 均值 8.47，ack n=8 均值 10.00；injection 和 conflict 两个条件缺失。smart − dumb = 1.533，bootstrap 95% CI [0.333, 2.933]（5,000 次重采样，种子 42）。样本小，且 84% 的分数是满分 10，不能推广为对模型的一般结论。

```bash
agent-dosimeter experiment analyze examples/observed/experiment-results.json
```

<p align="center"><img src="assets/chart-experiment-observed.png" alt="实验观测得分" width="85%"></p>

## 与 Python 源实现的差异

- 账本行按 id 折叠，一次开启/关闭只算一条。
- 时间戳需要显式时区偏移，或使用配置的无时区偏移。负时长会被排除并计数，不再用启发式平移。
- 源包里缺失的兄弟脚本所负责的检查改为原生实现。证据缺失记为 WARN“未审查”，绝不记为 PASS。
- 可选输入缺失时看板不会崩溃。
- 写入经过临时文件、fsync 和 rename。

## 开发

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo llvm-cov --all-targets --summary-only
```

设计文档：[docs/REQUIREMENTS.md](docs/REQUIREMENTS.md)、[docs/RELEASE_SPEC.md](docs/RELEASE_SPEC.md)、[FINAL_RELEASE_SPEC.md](FINAL_RELEASE_SPEC.md)。

## 许可证

可任选 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 之一使用。
