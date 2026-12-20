# 出包魔法师 v2.1.0 · 2026-12-21

[怎么玩](MENTOR.md) · [两手实战、对照实验和复现步骤](MENTOR-DEVELOPMENT.md)

## 本地玩家包

普通对局、血月和课堂分别检查场景切换与实际图片解码。发布包从独立目录构建，核对压缩包、内置的八张 WebP、版本号和服务状态。验证命令见下方。研究工具和早期试玩包的历史结果一并保留，本地玩家包只需启动服务端。

## v2.1.0 整局回放

Linux x86_64 和 Windows x64 各通过 86 项工作区测试。Windows 程序用 Wine 10 运行，未在原生 Windows 桌面测试双击启动。每个平台还验证了 16 种人数与内置 AI 难度组合。模型和插画的三个压缩包与 v2.0.1 内容相同。

两个平台都用上一版建立了四间普通房、四间学习房和一间未开局的房间。复制到 v2.1.0 后，已有局面和学习笔记能重新打开，开局前的旧房间也能开始记录整场。

另用 Linux 和 Windows 分别导出一局四人回放，交换平台导入。两局共 428 手，每一帧的牌面、行动和结算结果都相同。抽查的导师推荐相同，个别浮点估计末位略有差异。

- `tests/replays.py` 检查 2～5 人房间、旁观与参赛权限、完整行动、重启恢复、损坏文件拒绝，以及与原学习桌笔记的一致性。
- `tests/replay_ui.cjs` 通过真实浏览器下载再导入回放，检查视角切换、课后小笺、逐手重做、加速播放和返回原房间。桌面施法检查覆盖来源、实际受击座位、咏唱顺序及减少动态效果。
- `tests/release_resources.py` 从独立空目录校验三个资源包，检查损坏与本地修改的处理。

## v2.0.1 及此前的验证记录

- 在 Linux x86_64 上运行 release 程序。Windows x64 使用 GNU 目标交叉编译，在 Wine 10 下运行程序、单元测试和临时解压测试。没有在原生 Windows 桌面试过双击启动与浏览器联动。
- Linux 玩家包和 Windows 玩家包只带服务端一个游戏程序。解压后分别验证 2 至 5 人的四档内置 AI，共 16 种组合，每种都由相应难度实际走出第一手。还检查了两个网页入口、按需加载的课间题、导师推演、复盘、导出、单步演示和重启恢复。Windows 使用 Wine 运行服务端。
- Linux 试玩包和 Windows 试玩包均核对过归档校验值和包内文件，解压到有中文和空格的临时目录后，实际运行服务端、AI 和模拟器。核对 16 种人数与难度组合、网页资源、课堂、复盘、导出、逐步演示和重启恢复。Windows 测试直接启动包内程序。测试用的 Wine 禁用了桌面菜单组件，启动时出现过该组件的提示。
- 两个目标各通过 84 项工作区单元测试。默认跳过一项耗时的离线概率检查，已单独运行，见上面的实验记录。Linux 另跑了 `r4_arena`、`lesson_cases` 的两个测试和八套 Python 集成测试，检查了构建、格式与 Clippy。
- 用上一版程序创建独立的临时房间，再换成新版恢复，覆盖 2 至 5 人、固定的 AI 版本、练习回放和对应座位权限。困难和旧专家比对了 836 次决策及 560 场比赛。十个冻结版本另比对了 1,200 次观察与出招。
- 对 138 场合成比赛的 9,853 次决定做检查，包括 5,523 次四人桌决定。依次增加听众反向猜法、逐席试算累计分、同时调整整手和血量。每次都逐条对比改动前后的内容，仅去掉当次新增的 `echo.reversed`、`analysis.score_resets` 或 `keep_hit.extra_hp`，其余判断完全一致。逐席试算覆盖 1,354 个局面、4,656 次单独清分。另有 1,875 次同时调整整手与血量。核对了 46,486 个候选动作、118,830 个首招分支以及按组拆出的差距。误差绝对值最大约为 `6.22e-15`。
- 表达检查另含 21 道内置题及两个少见的局面，共 9,876 个位置、37,429 对招式。逐步走过 505,863 个试走节点，检查了 8,399 次未估胜算的合法咒语。翻牌时的逆推用独立的正向枚举核对了 2,172 次。逐手在亮牌前截断观察，另行取得当时的推演，再对照 10,611 种与各自历史相容的手牌。核对了 11,606 种起手能中的后招演算与 12,796 次第一声就念空的判断。对各时点历史记录中可分成持有和未持有两组的 455,972 处概率更新，按网页试算公式逐一核回。这里包含同一条线索在之后几手重复出现的情形。
- 取上面 9,876 个位置中的 41,747 个咏唱起手，逐一检验手牌假设，共 125,126 次。将计划展开成完整的命中、念空、骰点与翻牌记录，按整条路线一次计数，核对逐声扣掉手牌和秘密石的条件算法。又把清空路线的总概率与相应手牌的贡献逐一比对。224 个起手能列完所有手牌，还核对了这些手牌加权后与全部收尾路线的总概率一致。
- 在另外 20 场模拟比赛中抽查 384 次交棒。按规则引擎走遍下家可连续命中的法术，分别试完各骰点，与网页的 1,382 条收尾路线逐条比对。得分、余血、秘密石数量、获胜者与结束原因均一致。另有 296 次可以在交棒时额外加一滴血，77 次延迟或阻止了下家这一回合让本席出局。只核对可行路线，不代表这些路线会在实战出现。
- 网页通过 TypeScript 与 Vite 构建。Chrome 隔离测试跨 320 至 1920 像素共 15 个宽度检查主要页面。覆盖白昼与血月的优先级、练习人数、隐藏提示、复盘、重做、试走、课间题、存题、导出、结算与原班再开。另在 320 与 1366 像素宽度分别走遍 21 道课间题的全部 141 个合法选项。每次都核对回答、试完可用的追问、跳到原始数据再返回，检查折行和重做。每个宽度包括 84 次普通对照、28 次确定念空且未估值、8 次涉及假喊的回答、21 次同选和 113 次追问。

## 最短复查路径

房间集成测试会在本机临时端口启动服务。如果开发环境配置了 HTTP 代理，请把 `127.0.0.1` 和 `localhost` 加入当前终端的 `no_proxy` 或 `NO_PROXY`，让测试进程直连本机。

本次验证使用 Rust 1.100.0、Node.js 24.22.3、`playwright-core` 1.66.0 和 Chrome 157，另需 Python 3 与网页锁文件对应的依赖。在 `games/trouble-magician` 目录中执行。浏览器测试可以通过 `NODE_PATH` 指向 `playwright-core` 所在的 `node_modules`，用 `CHROME` 指定 Chrome 程序。

```sh
python3 tools/resources.py --all
(cd web && npm ci && npm run build)
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -j 1 -- -D warnings
cargo build --release --locked --workspace -j 1
cargo test --release --locked --workspace --lib --bins -j 1 -- --test-threads=1
cargo test --release --locked -p magician-ai --example r4_arena --example lesson_cases -j 1
cargo build --release --locked -p magician-ai --example lesson_cases --example lesson_view -j 1
python3 tools/build_lessons.py --check
MAGICIAN_LESSON_VIEW=target/release/examples/lesson_view python3 tests/learning.py
node tests/learning_ui.cjs
python3 tests/replays.py
node tests/replay_ui.cjs
python3 tools/resources.py --pack releases/resources-v2.0.1
python3 tests/release_resources.py releases/resources-v2.0.1
target/release/examples/lesson_cases --edges | node tests/mentor_voice.cjs
python3 tests/mentor_reveal.py --plans | node tests/mentor_voice.cjs
python3 tests/mentor_replies.py | node tests/mentor_voice.cjs
```

先按[打包说明](../releases/README.md)生成对应平台的归档，再验证解压后的游戏。在相应的原生系统上无需另指定运行器。Linux 上复核 Windows 版本时，给第二条命令加 `--runner` 和 Wine 运行器的路径。

```sh
python3 tests/mentor_preview.py releases/v2.1.0/trouble-magician-v2.1.0-linux-x86_64.tar.gz
python3 tests/mentor_preview.py releases/v2.1.0/trouble-magician-v2.1.0-windows-x86_64.zip
```

完整的集成回归还需在 `MAGICIAN_BASELINE_DIR` 指定旧专家所在的可执行程序目录，里面有同平台的 `magician-ai` 与 `magician-server`。所有测试都应使用临时数据目录。

```sh
export MAGICIAN_BASELINE_DIR="$PWD/target/round4/original"
for test in integration builtin_neural ai_pacing neural_integration hard_regression ai_frozen_regression round4_rooms
do
    python3 "tests/$test.py" || exit 1
done
```

## 历史记录

# 首版验证记录 · 2026-11-07

2026-11-08 NN 第三轮：新增 6,291,456 步 PPO、205,268 场训练比赛；双人候选对上一版 NN 的 6,000 局获胜份额 52.02%，两项检验共同 95% 区间 50.68%～53.38%，通过晋升；最后的 refine 独立检验未通过，保留研究版。12,000 局主要检验＋12,000 局新旧模型风格对照全部记录。Rust 32 项测试、Python 8 组数值／恢复／跨语言测试、十个旧策略 1,200 次回归、2～5 人默认模型完整比赛、完整 HTTP 游戏及持久化重启、两个真实外部 NN 客户端均通过。完整 HTTP 测试先发现测试中写死了上一版专家名称，修正为读取当前晋升清单后重新完整运行通过；游戏规则无须为此改变。新增覆盖：独立价值梯度、先验门控、网络扩展保持功能、双人对手混合覆盖、搜索信息边界及精确终局计算。研究包另存 r3，旧发布包不改；本轮未修改前端交互。详见 [NN 第三轮报告](AI-NN-ROUND3.md)。

2026-11-08 NN 第二轮：新增 3,276,800 步 PPO 与 119,876 场训练比赛，17,000 局主要独立测试的四项校正区间均超过旧专家基线，晋升按人数选择的 NN 模型；旧专家 planner-v3 转为困难。Rust 26 项、Python 5 组训练测试、十个旧策略 1,200 次回归、2～5 人默认模型完整比赛、内置 NN 持久化/重启及前端构建通过。详细训练、正式评测和局限见 [NN 第二轮报告](AI-NN-ROUND2.md)。下面的首轮结果为历史记录。

最新 NN 首轮已完成 245,760 步 PPO、12,473 场训练比赛和 8,800 局独立评测，保存 22 个模型；未晋升默认专家。Rust 25 项测试、4 组训练数值/恢复测试、真实双 NN 客户端 HTTP 完整对战、原有集成测试、840 次旧策略回归和前端发布构建均通过。详见 [NN 首轮训练报告](AI-NN-ROUND1.md)。

后续第二轮已升级默认专家为 planner-v3；24 项单元测试、旧版本 840 次可执行程序回归、含推断记忆重启的 HTTP 集成测试均通过。新增 12,100 局独立对战和十版本源码快照，见 [第二轮 AI 报告](AI-ROUND2.md)。

## 玩家便携包验证（2026-11-07，r2 更新于 2026-11-08）

- 使用 Windows GNU release 构建的 `magician-server.exe`、`magician-ai.exe` 和 `web/dist` 生成 `releases/trouble-magician-player-2026-11-07-r2.zip`；包内不再需要 Node.js、Rust 或 Docker。
- 压缩包用 Windows `Expand-Archive` 和 Python `zipfile` 解压，中文文件名、UTF-8 标记、逐文件 `CHECKSUMS.json` 均校验通过。
- 在包含中文和空格的临时路径中双击/调用 `启动游戏.bat`，服务器成功启动，`/api/health`、首页和带哈希的 JS/CSS 均返回 200。
- 用 headless Chrome 实际点击首页「✦ 和 AI 开一局」：自动创建房间并开局，4 个座位为 1 名真人 + 3 名内置 AI（apprentice-v1 / tactician-v1 / planner-v1），轮到真人先行，截图见 `reports/player-release-quick-ai.png`。
- 手牌可见性更新：每轮 `round_end` 和比赛 `finished` 后真人参与者 `players[自己].hand` 返回，浏览器验证 2 人局终局本人手牌 5 张全部亮出、4 人局轮间本人手牌亮出；全内置 AI 房间的旁观房主返回所有 `players[].hand`，headless Chrome 验证 4 个 AI 座位暗牌数为 0、提示“全 AI 观战 · 所有手牌可见”；外部 AI 房间和普通混合对局仍保持旁观者无手牌，AI 席位也不会收到自己的终局手牌。截图见 `reports/player-release-all-ai-hands.png`、`reports/player-release-round-end-hand.png` 和 `reports/player-release-finished-hand.png`。
- `cargo test --workspace`（26 项）、`tests/integration.py`、`tests/ai_pacing.py` 和前端 `npm run build` 均通过。
- 未在全新 Windows 机器上做安装测试，也未购买代码签名证书；Windows SmartScreen 可能提示“未知发布者”。局域网联机依赖 Windows 防火墙放行和同一网段。

下列内容为首版历史检查。

- 前端 TypeScript 检查及 Vite 发布构建通过。
- Rust GNU debug / release 构建通过。
- 核心 12 项单元测试通过；其中压力测试覆盖 2～5 人、每人数 100 个种子，逐步检查所有石头守恒与生命上限。
- 真实 HTTP 集成测试通过：两位真人完成比赛、权限拒绝、过时行动拒绝、非法操作无副作用、重启恢复、2～5 人全 AI 席位、混合难度、难度不匹配拒绝、修改难度取消就绪、旁观视角。
- JSONL 集成测试通过：reset、observe、step、snapshot/restore、非法操作。
- 浏览器实际验证：建房、第二标签页邀请入房、开局、施法成功/失败、递增连唱限制、收手补牌、重连恢复，以及建房时为每个 AI 选择独立难度。检查桌面与窄屏布局。
- 模拟器单线程 100 万场完整比赛约 3.369 秒，详见 [测量细节](SIMULATOR.md)。

本机没有 Docker，Dockerfile 和 Compose 配置已提供但未实际构建容器；尚未连接个人网站的主机或域名，也未执行公网部署。当前房间服务适合单实例、小规模使用，未做高并发负载测试。后续 AI 阶段已实现并验证四档启发式策略、内置 AI 自动行动/推进轮间、AI 记忆重启恢复和独立种子联赛，最新 NN 进展见页首。结果与局限见 [AI 文档](AI.md)。
