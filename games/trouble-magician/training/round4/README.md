# 第四轮 AI 的训练与复核

所有命令在 `games/trouble-magician` 目录中运行。玩游戏只需要编译好的服务端和前端。下面的研究工具另外使用 Python 3、NumPy、PyTorch 和 Rust examples。公开对局采用标准规则，选手只接收对应座位的观察。研究记录保存自对弈种子和动作，不使用玩家存档或房间凭证。

## 先复核已有结果

合集保留了训练代码、游戏权重和部分报告。下列历史实验的完整复核还需要单独的研究归档，其中包括候选模型、原始成绩和当时的测试程序。玩游戏和生成玩家包都无需这些归档。

`models/round4/` 顶层的权重供程序编译使用。`research/` 中保留对手、早期教师、验证结果和导出来源。`reports/ai/round4/` 保存压缩过的同牌轮换成绩、成对干预记录和统计摘要。只复核结果无需重新训练，也不需要读取 `training/runs/`。

```sh
python3 training/round4/provenance.py
python3 training/round4/test_round4.py
python3 training/round4/fair_bound.py
python3 training/round4/development.py
python3 training/round4/sensitivity.py
python3 training/round4/recognition.py
python3 training/round4/retention.py
python3 training/round4/other_calls.py
python3 training/round4/general.py
python3 training/round4/matchups.py report
python3 training/round4/matchups.py report --additional
python3 training/round4/audit_bluff.py
python3 training/round4/hiding_effect.py
python3 training/round4/audit_ratings.py
python3 training/round4/validate.py report
```

`audit_bluff.py` 逐条检验已有分支，`audit_ratings.py` 和 `validate.py report` 从原始成绩重算统计量。复核命令不覆盖已有的统计结果。重算使用 NumPy 的线性代数和抽样实现，跨环境复核时应考虑浮点误差。只需检查随版本发布的内容有没有变化时，构建 release 后运行 `python3 tests/promoted_models.py`。另可运行 `python3 tests/dragon_replay.py`，通过两个独立 AI 进程和模拟器复演假喊与防骗。

## 给本机留出资源

Linux 上可用以下方式启动研究命令。所有通过同一个包装器启动的进程共享同一组 CPU，按逻辑核数的三分之一取整，至少 1 个、最多 8 个，并让前台程序优先使用处理器和磁盘。设置只作用于子进程。程序不会改变游戏服务或系统全局调度。在没有 Linux 调度接口的平台上，用各脚本的 `--workers` 控制并发。

```sh
python3 training/round4/workload.py cargo build --locked --release -p magician-ai --examples
python3 training/round4/workload.py python3 training/round4/check_streams.py
python3 training/round4/workload.py python3 training/round4/replay_check.py
python3 training/round4/workload.py python3 training/round4/check_policy.py --replay
```

- 本目录下的训练默认使用 CPU。支持 GPU 的训练器需明确传入 `--device cuda` 才会启用 GPU。`train_signals.py` 固定使用 CPU。
- `corpus.py` 默认只记游戏轨迹。需要估计交棒后的收益时才加 `--handoffs` 保存同名二进制标签。`--encode` 是显式生成大特征文件的兼容选项，日常训练可以省略。
- 读牌、校正、续局与信号训练可通过标准输出管道直接接收特征。`--cache-mib` 是单个训练进程中训练集与验证集共享的压缩缓存限额，默认 2048 MiB。模型、批次和 Python 本身还需要额外空间。缓存不下时每轮重新编码，设为 0 可始终逐轮回放。常规流程不把未压缩张量写入临时文件。
- `check_streams.py` 用小样本对照 15 种二进制格式。`replay_check.py` 按 `research/corpus.json` 复生成 23 组各 32 局的动作，另检查有交棒标签的前 4096 字节。这是有限抽查。不要把 `--runs` 指向清理过的训练目录，该选项只供从完整源数据登记指纹。
- 评测把每副牌的一轮全部座次汇总成一条结果。只记录必要的成绩，不保存逐步推理张量。大批量联赛可以分阶段运行，长时间占用 CPU 前先评估小样本成本。
- 评分、四人策略对比、独立验证和假喊审计先在内存里压缩成绩，完成后才写入正式文件。默认不保存中间批次。长任务需要断点续跑时，可以把 `MAGICIAN_EVAL_SCRATCH` 指向单独的私有内存盘目录，并把 `TMPDIR` 也设到内存盘上。保持这个目录不变，重跑同一个未完成阶段会复用其中程序、模型和参数相同的完整批次，成功后清除相应缓存。假喊审计以 2500 场为一批。已经完成的四人策略对比列无需重跑，按 `--tables` 指定剩余列。

## 小批量复现实验

下面的示例只生成 64 局训练和 32 局验证，用来检查环境、特征管道及跨语言推理。使用全新的输出目录。若希望完全在内存中做这组小测试，Linux 上可以用 `mktemp -d /dev/shm/magician-XXXXXXXX` 建立目录，并把 `TMPDIR` 和 `run` 指向它。空间有限时请勿把完整语料放入内存盘。

```sh
run=$(mktemp -d)
python3 training/round4/workload.py python3 training/round4/corpus.py signals-train --limit 64 --out "$run"
python3 training/round4/workload.py python3 training/round4/corpus.py signals-test --limit 32 --out "$run"
python3 training/round4/workload.py python3 training/round4/train_signals.py --data "$run" --out "$run/fit" --epochs 1 --cache-mib 128
target/release/examples/check_export "$run/fit/signals-1.bin" "$run/fit/signals-1.probes.json"
```

`signals` 从 `reader14.bin` 初始化，在 10 组旧动作概率上约束新模型与旧模型的差异，另加两组输出识别只对下家藏线索和对全桌藏线索。正式训练用 16,000 局，另用 2,400 局按验证损失选轮次。这个验证集参与了模型选择。最终晋升的发牌与之分开。

## 各训练器的输入

| 工具 | 输入与用途 |
|---|---|
| `corpus.py` | `SOURCES`、`HELD_OUT`、`TEACHER_MAP` 列出起始种子、场数和生成器。按需生成单一来源，`record-all` 会跑完整训练语料，不含最终干预样本。 |
| `train_reader.py` | 输入目录有 `train.jsonl` 和 `val.jsonl` 时用 `reader_data` 编码。若存在旧 `reader_train.bin` 则使用二进制数据。`families` 和 `general2` 是四人与其他人数的主要切分，前者用 `--rich --families`，后者用 `--rich`。 |
| `train_calibration.py` | `--train` 和 `--val` 都可给多个四人轨迹文件。`--observer` 决定从哪一个原始后验抽样。用 `--train-limit` 和 `--val-limit` 限制每个来源的局数，`--shared` 在八种法术间共享参数。 |
| `train_value.py` | 对 `--aware`、`--reach` 或 `--population` 可给 `.jsonl` 与同名前缀的交棒标签。启用 `--reach` 时用 `--tracked` 列出包含对手风格追踪列的输入。`--population` 另读 `--profiles` 指定的续局表。 |
| `round_equity`、`train_equity.py` | 按座次记录一轮结算，逆序计算积分状态价值。`--population` 表还保留下轮先手相对于各类型选手的位置。 |
| `feint_data`、`train_feint.py` | 在同一真实发牌上跑多种应答分支，保存少量符合条件的场景标签。四个初始化分别拟合局面收益和下家首招。`prior.py` 估计公开局面对应的假喊概率。 |

`research/training.json` 记录每个导出文件的字节数、哈希、原始文件名、可用训练参数和所选轮次指标。历史模型部分使用 GPU 训练。切换设备、批次次序或流式读取方式后，重新训练得到的参数可能不同。教师回放、部署版本和独立测试应以保留的权重为准。

## 复现候选比较

以下都是长时间计算。建议在新工作副本中保留源码、权重和教师清单，另建空的 `reports/ai/round4`。已有的同名对局文件不会被运行程序覆盖。可先用 `--games 240` 小规模检查四次 `matchups.py run` 和对应的汇总命令。正式开发对照每个候选与每种牌桌组合各用 4,800 场。

```sh
run4() {
    python3 training/round4/workload.py python3 "training/round4/$1.py" "${@:2}"
}
run4 general --run
run4 matchups run
run4 matchups report
run4 matchups run --additional
run4 matchups run --stable
run4 matchups run --threats
run4 matchups report --additional
```

上述函数适用于 Bash。初次比较的十行结果保存在 `choice-*`，改为有针对性地藏招的四行存在 `recognize-*`，减慢对手记忆衰减的两行存在 `steady-*`，按听众威胁调整权重的两行存在 `stakes-*`。追加行只改变参赛者，三名对手、座次与发牌保持不变。第二次 report 用全部十八行重算。两次都属于开发阶段。要复查读牌与搜索误差，先用 `corpus.py` 按需生成 `q5-test`、`q6-test`、`pop-test`、`q7-test`、`signals-test`。每组取至少 960 场，依次运行 `run4 sensitivity --data "$run"`、`run4 recognition --data "$run"` 和 `run4 retention --data "$run"`。

## 校准与独立验证

先确定简单和困难，困难使用上代专家 `r3`。标准以简单和困难的 Elo 中点为目标。每个阶段的种子、局数和布局由脚本固定。`fine` 在原始整数网格之外补充战术权重 4.2%～12.5% 之间的 16 个小数版本。`ladder freeze` 据 503 个候选冻结前三档。随后单独评估专家，`ladder report` 会检验前三档与 `models/round4/levels.json` 完全相同。

```sh
r=reports/ai/round4
run4 rating --out "$r/reference.jsonl.gz"
for step in grid neural legacy legacy-all gaps dense regional fine; do
    run4 calibrate "$step"
done
run4 ladder freeze
run4 rating --challenger expectimax-v4 --seed 2100000000 --out "$r/expert-reference.jsonl.gz"
run4 ladder report
run4 audit_ratings
```

`ratings.json` 的 `closest` 字段列出最接近目标的版本。新版专家有独立的策略名，以免改变已保存房间的行为。下列命令先固定配置及哈希，再用独立发牌测量，汇总后检查所有人数的专家对旧专家、所有相邻与跨档比较。四人局还检查多种对手组合。

```sh
for step in plan primary ladder stress easy mixed contenders signals report; do
    run4 validate "$step"
done
```

另用 `corpus.py` 生成两份未参与调参的 `audit-league`、`audit-specialist` 完整轨迹。将本次实际冻结的策略名赋给 `variant`，再运行 `run4 audit_bluff --run "$variant" --data "$run"`。本版的策略名可查看 `models/round4/promotion.json` 的 `four_player_policy`。审计会重新模拟所有符合条件的行动，包括专家认为不值得尝试的假喊。验证程序同时检查部署版选招与概率。整场启用和禁用假喊的差异另外保存在 `validation.json` 的 `paired_calls`，两组统计的分母不同。`check_policy.py --replay` 会抽取出现过假喊的发牌，从开局起独立运行两种策略，核对中途复制牌局得到的成绩。其他法术的开发对照用上述五份完整测试集，运行 `run4 other_calls --data "$run"`。

用相同的 `variant` 运行 `run4 hiding_effect --run "$variant"`。它从 `protocol.json` 的七组四人验证中复用 103,200 场的发牌和对手，给第一席移除隐藏线索的代价，保留原先的读牌、校正、先验和假喊策略。从开局重打，按对手顺序分层，以一副牌的四次轮换为单位估计差异。实际动作与未扣除信息代价时的原始首选不同，算一次改选。只计至少两个有限估值且没有主动假喊的决策。每个对局的四次轮换都参与收益估计。

完成所有验证并构建 release 后，执行 `python3 tools/round4_report.py`。它用本地模拟器逐步重放九条对局分支，把手牌、分数和各组汇总写入 `docs/AI-ROUND4.html`。页面无需网络或游戏服务。已有页面用 `python3 tools/round4_report.py --check` 核验。有 Chrome 或 Chromium 的环境还可运行 `python3 tests/round4_report.py` 检查交互、手牌遮挡和小屏显示。

最后的 `promote.py` 在核对独立成绩、部署程序、成对分支、离线复盘和 Elo 映射后写入本地发布清单及 `packaging/bots.json`。复查已发布成绩时无需调用此步骤。新版本还应运行工作区测试、房间重启测试及旧策略回归，确认无误后再打包。
