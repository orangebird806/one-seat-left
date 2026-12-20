# HTTP 房间与 AI 接口 v1

所有接口以 `/api` 开头。请求和返回均为 JSON；有凭证的请求使用 `Authorization: Bearer <token>`。不要把 token 放进 URL。HTTP 客户端使用 HTTPS 连接部署后的站点。

## 服务状态

`GET /api/health` 无需凭证。v2.1.0 服务端返回 `{"ok":true,"ruleset":"standard-1","version":"2.1.0"}`。其中 `version` 是服务端的版本号，房间与 AI 接口仍为 v1。

## 创建与加入

`POST /rooms`：

```json
{"name":"研究对局","player_name":"房主","players":5,"ai_count":5,"participate":false,"ai_difficulties":["easy","easy","normal","hard","expert"]}
```

`players` 是总参赛人数 2～5；`ai_count` 为 0～总人数；房主参赛时至少为房主保留一个真人席位。其余席位由真人加入。返回 `{"code":"ABC123","token":"…"}`，token 为房主凭证；参赛房主同时拥有座位 0。

`POST /rooms/{code}/join`，请求 `{"name":"昵称"}`，返回加入者独立凭证与房间码。不需要已有凭证。无空位或已开局时拒绝。

`GET /rooms/{code}/agents`，仅房主可读，返回 `agents` 数组，每项包含 `seat`（0 起始）、`name`、`token`。token 仅控制对应 AI 席位；获取此列表不会启动 AI。学习桌只返回外部 AI 的凭证。

`ai_difficulties` 可省略，默认所有 AI 为 normal；提供时必须与 ai_count 等长，按 AI 席位创建顺序逐个指定。每个席位可独立选 `easy`（简单）、`normal`（标准）、`hard`（困难）或 `expert`（血月）。难度不改变规则或隐藏信息权限。新字段 ai_driver 可设为 builtin 或 external；缺省 external 保持兼容，网页默认为 builtin。内置模式不需要 ready。服务端在开局后推进内置 AI，学习桌可暂停。

`POST /rooms/{code}/agents/config`，仅房主可用，发送 `{"revision":3,"seat":1,"difficulty":"easy"}`。仅开局前可修改，修改外部 AI 难度会取消就绪，必须由客户端重新确认；内置 AI 则保持就绪并重建策略配置。凭证不变。返回最新房间状态。`state.seats[]` 和 `agents[]` 都有 difficulty 字段（真人为 null），客户端应读取当前配置。

`POST /rooms/{code}/ready`，AI 客户端使用自己的凭证，发送 `{"difficulty":"easy"}`，明确确认已加载该席位所选难度。缺少难度、与当前配置不同或客户端不支持对应策略时，不应就绪；服务端会拒绝缺失或不匹配的确认。客户端不得默默替换为更高难度。当前就绪是持久标记，不是在线心跳；客户端断开后不会自动移除标记。内置 AI 不需要调用本接口。

内置模式将 `easy` 解析为 `apprentice-v2`，将 `expert` 解析为 `expectimax-v4`。如服务端显式配置了旧网络覆盖，血月席位会使用指定的网络。`hard` 使用上一版专家 `r3`，按人数加载原来的残差网络。`normal` 按总人数解析为最接近简单和困难 Elo 中点的版本。房间保存具体版本和席位记忆，服务重启后仍按原配置继续。外部模式由客户端实现策略、模型和预算。各席只根据自己有权看到的信息行动。

## 学习模式

创建时可传 `"learning":true`，缺省关闭。真人席位总数 `players - ai_count` 不能超过 1，空位也计算在内。学习桌优先显示白昼。其他房间须至少有一个 AI 且全部 AI 设为 `expert` 才显示血月。难度的协议值保持不变。

`state` 另有 `learning`、`playback`、`lesson_seat` 和 `review_sequence`。后三项在不可用时为 null。`lesson_seat` 是本次请求有权查看的导师视角。`review_sequence` 是本人最近一次施法或收手的行动号。桌面只返回索引，笔记按需取。

以下路径相对于 `/api/rooms/{code}`，都需要原座位凭证。

| 请求 | 用途 |
|---|---|
| `GET /lesson` | 返回 `{revision,lesson}`。只在 `playing` 或 `choose_secret` 可用。真人只能看自己，全 AI 局的旁观房主跟随行动席位。有真人的旁观房主及 AI 客户端不能取笔记。 |
| `GET /recap` | 仅学习桌真人本人。至少做过一次施法或收手后可用，返回 `{revision,seat,entries}`。每条包含 `number,round,hp,score,hand_count,can_stop,played,advice`，最后两项各含 `{action,hit,value}`。收手的 `hit` 和未经评估的 `value` 是 null。 |
| `GET /review` | 返回该真人最近一次施法或收手的复盘，轮末和赛后仍可访问。 |
| `GET /review/{number}` | 回看本人已走过的指定一手。返回 `{revision,game,lesson,action,decisions,trail}`。`game` 和 `lesson` 截止到出招前，实际选择单独放在 `action`。`decisions` 是可复盘的本人行动号列表，`trail` 是出招前本轮的公开经过。 |
| `GET /observations/{number}` | 返回本席从开局到指定出招前的观察数组。仅真人本人可用，包含本人已执行的施法、收手，以及当前轮到本人施法的时点。 |
| `POST /playback` | 仅学习桌房主。发送 `{"revision":6,"playback":"paused"}`，可选 `auto`、`paused` 或 `step`。返回更新后的房间状态。 |

行动号从 1 开始，取秘密石和开启下一轮也占号。复盘与导出第 N 手时，最后一帧是 `sequence=N-1`，本人的暗手始终为空。导出记录保留本人已见的秘密石和对手可见手牌，省去重复的旧事件列表。不要把复现文件视为完全公开的对局记录。查看及导出均不改房间修订号。

全内置 AI 学习桌从暂停开始。其他学习桌默认自动。单步要求当前已暂停并轮到内置 AI，或全内置 AI 桌处于轮间。请求本身将修订号加一，再由后台完成一步、恢复暂停并再次增加修订号。暂停不限制真人和外部客户端提交自己的合法行动。轮到真人、游戏结束或自动播报状态下请求单步会被拒绝。

### 笔记字段

- `lesson.seat` 和 `lesson.sequence` 对应请求时的观察。客户端同步当前笔记时也要核对房间、修订号与视角，避免显示过期建议。复盘的序号对应历史桌面。
- `probabilities`、`physical`、`mean_hand`、`mean_deck` 按法术 1 到 8 索引，第 0 项占位。`hands` 最多给出三种整手组合及联合概率。`clues` 比较听到某一声时的读牌变化。可选的 `reading` 则在当前桌面上追踪线索，数组中的候选手牌始终按 `hands` 的顺序。
- `clues[].without[s]` 和 `with[s]` 比较出招当时的估计。两边都已经考虑公开结果和补牌。`chances[s]` 若有值，依次是咱们没有、有该法术时，估计对方选这招的概率。网页的「换个读法」基于这两个条件在本地重算单步持有概率。`analysis.tests` 中的 `ignore` 试验则保留后续进展，报告眼下的变化。
- `action` 是建议，`reason` 标记出招阶段，`estimates` 和 `analysis` 可为空。`analysis.lines` 分列候选的整场获胜份额、条件分支、连唱与结算。`analysis.tests` 记录改动一个条件后的实际重算结果。`values` 中不适用的招为 null，0 号是收手。`signals` 是信息开关的对照，`discretion` 和 `misdirection` 只有相应的决策步骤介入时才返回内容。
- `analysis.tests` 中的 `keep_hit` 保留当前起手命中率，在命中的手牌中将首选组合的条件概率调回仅数牌时的水平。`after` 为改动后的整手概率。可选的 `extra_hp` 只在此基础上给自己加一滴血，沿用调整过的同一组手牌权重。`hp`、`spell`、`values`、`discretion` 依次为新的血量、实际选择、九个位置的估值和是否为了藏线索而改选。与原局、单加一血和只改整手三次比较都齐全时，网页可展示合并两项改动后的结果。
- 全桌累计分归零后若会换招，且原来至少两席有分，`analysis.score_resets` 可提供逐席归零的试算。每行只改 `seat` 指向的一个座位，保留血量、秘密石、手牌推测和其他人的累计分。`spell` 是实际选择，`values` 是各招重算的整场估计。因为防泄漏而选择较低估值时 `discretion` 为真。若不能在同一组候选招上比较所有座位，省略整个字段。
- `lines[].branches[]` 中的 `chance` 在同一层相加为 1。`follow.spell=0` 表示选了收手。`follow=null` 时如有 `payout` 已结算，念中又没有结算时则未展开后续选择。`next` 可选，只含这条推演实际选中的续招，机会以此前结果为条件。不要把多层概率直接相加。`die=0` 表示该处不区分骰点，`secret=0` 表示该处没有枚举秘密石的具体牌面。
- 「试走」交棒后的下家路线由网页枚举。只取本席可见的下家手牌、分数、血量和秘密石数量，假定下家选中的法术均命中。这些路线与 `lines[].outcomes.next` 的估计含义不同，不带概率，也不参与选招。
- `lines[].limits` 依次限制本回合最多念 1 到 5 声。`without_follow[s]` 允许首招，后面禁用 s。`prizes.when_won` 以本回合拿下本轮为条件。`prizes.without[i]` 以原座位编号为索引，只在自己赢下本轮的路线去除本次连唱新得的秘密石奖励或某位对手的存活得分，重新结算后返回整条线的胜算。
- `analysis.signals.states` 按位组合是否使用读到的线索、预计别人听见本次宣告和保留本次念空标记，位值依次为 1、2、4。`branches[].echo.responses` 如有值，按听众掩码记录第一声念空并交棒时的反应估值，最低位是下家。`echo.cues` 按行动顺序给出该席位估计的听众把握，依次为略过和计入这声咒语。`echo.reversed` 若有值，以相同掩码记录反向试算。勾选者的把握改为 `min(1, 2 × 略过 − 计入)`，其余照略过时算。每次都保留咒语计数，重算关联输入并调用交棒网络。这些都是当前席位的推测和假设。
- 全 AI 演示的旁观房主看到的是当前行动席的推测，其中会考虑那一席已经翻到的秘密石。涉及刚刚翻到的真实牌面时，不返回 `repeat` 和 `revisit`。后续推演中的 `branches[].secret` 仍是设想的各种结果。概率和剩余数量本身也可能提供线索。
- `analysis.signals.sequence` 如有值，`quiet` 表示让别人听不到接下来整串咏唱，`first` 只让他们听见第一声。配合 `states[5]` 只听见后面和 `states[7]` 都听见，可以比较前后两部分的影响。每次都重选后招。别人的过往宣告、当前手牌推测、本人念空的记录和实际法术效果都保留。
- `analysis.repeat` 如有值，表示本人刚刚成功念出了第 `number` 手的法术 `spell`。`first`、`pair` 分别是出招前持有至少一块、两块的估计概率。已知念中时，原来的估计为 `pair / first`。`conditional` 还考虑了随后看到的秘密石 `secret`（0 表示没有新翻牌）。可与当前的 `probabilities[spell]` 比较。
- `analysis.revisit` 只在上一声念中、能对上上一页的后招且最终建议变化时出现。`number` 是上一声的行动号，`spell` 是本人实际施放的法术，`advised` 是当时建议，`expected` 是沿实际分支推演的下一招。`probabilities` 以当时已预想的命中与已展开的秘密石为条件。`tests` 中的 `hand`、`scope`、`table` 分别还原旧猜法、推演范围和对全桌的估计。`hand_scope` 同时还原前两项。这些对照只比较胜算。`carried` 如有值，表示沿用旧整手分布再走完当前整套选招程序，包括对打法和泄漏线索的考虑。`carried.spell` 和 `tests.hand.spell` 可能不同。
- `analysis.confidence` 取一个影响较大的猜测。`stone` 为 null 时选的是 `hands[0]` 的整手组合，否则是持有该法术。`points` 从数牌或前一页的条件估计（`earlier=true`）向当前把握排列。每个采样点的 `probability` 是所调的概率，`hit` 是当前原推荐在该点的命中率（收手时省略），`values`、`spell` 和 `discretion` 分别记录整场估计、实选和是否为了藏线索而放弃更高胜算。只对这一个事件重新分配权重，同组内手牌的相对比例保持不变。选招可能来回改变。
- `analysis.misdirection` 和 `analysis.declined` 分别用于已采用、已比较但放弃的巨龙试探。未触发专门比较时两者都没有值。两招的整场估计分别为 `expected` 和 `ordinary`，后者对应 `normal`。对比这两个数时不混用常规搜索的估计。`weights` 和 `replies` 依次按听众当真、防备、忽略记录假设比重及各条件下跟念的机会。`checks` 依次判断平均增益是否超过 `margin`、被识破的损失、成功的收益、声音影响和压低跟念机会的幅度是否达标。
- 复盘中的「翻牌对答案」只在网页上使用本轮已结算的真人视角、轮末手牌与公开日志倒推。对每种与这些记录相容的手牌，网页可用原有 `branches` 检查第一处念空或当场收尾机会。`GET /review`、`GET /recap` 及导出接口均不附加这份结果。新一轮、旁观视角和缺少完整本轮日志时不显示。
- 上述内容是当前版本的只读解释。提交行动仍以实时 `game.legal_actions` 为准。界面读法见[白昼课堂](MENTOR.md)。

## 赛后整局回放

普通、血月和学习桌从开局开始记录。`state.replay_available` 只在整场结束、记录完整且当前身份有权查看时为真。旧版已开局的房间缺少记录时仍可继续游戏。

- `GET /rooms/{code}/replay` 用房主或参赛真人凭证下载整局。服务端重走每步并核对终局，外接 AI 凭证不能导出。文件隐去房间码、昵称、凭证和 AI 内部状态。**发牌种子与整局行动可还原全部手牌及秘密石。**
- `POST /replays` 接收 JSON。把完整文件对象放进 `replay` 字段，再传 `page` 和可选的 `seat`。无需房间凭证，服务端按标准规则检查整场行动、比分和赢家。请求不创建房间，不写存档。请求体限 256 KiB，最多 2048 手。
- `seat` 为从 0 开始的座位编号，省略时用文件的 `focus`。`page` 为 `table` 时，返回 `frames` 和 `hands`。第 0 帧为开局，第 N 帧为行动 N 结算后，每帧只附上新增事件。该视角本人的手牌单独放在 `hands` 的对应位置，方便选择翻看。
- `page` 为 `recap` 时读取指定席位的课后小笺。`page` 为 `review` 时可传从 1 开始的 `number`，回到该席施法或收手前的观察，省略时取该席最近的一手。导师只使用当时看得见的信息。

文件的 `format` 为 `trouble-magician-replay-v1`，`ruleset` 对应引擎规则版本。`seed` 为十进制字符串，避免 JavaScript 整数精度损失。`first` 是起始席位，`seats` 记录各席类型及 AI 配置，`actions` 按顺序保存 `[seat, action]`。`scores` 和 `winners` 记录终局结果。手工还原的旧档可用 `uncertain_secrets` 标记无法核实的选石行动号，网页会提示可能影响推演。

## 观察与开局

`GET /rooms/{code}/state`：返回房间 `revision`、`seats`、`seat`、`is_host`、`game`。开局前 `game` 为 null。建议每秒获取一次，行动失败后重新获取。

`POST /rooms/{code}/start`：房主发送 `{"revision":5,"first":0}`。所有席位必须占用且就绪。`first` 为起始玩家（实体规则最年长者，由房主选择）；网页对局的种子来自服务端随机源，游戏中不公开，终局后随整局回放导出。

`game` 的主要字段：

| 字段 | 说明 |
|---|---|
| `ruleset` | 当前 `standard-1` |
| `viewer` | 自己的座位，旁观者为 null |
| `phase` | `playing` / `choose_secret` / `round_end` / `finished` |
| `turn` | 当前行动座位；轮间为下一轮起始座位 |
| `round` | 从 1 开始 |
| `players` | 所有人生命、积分、手牌数量与可见信息 |
| `minimum` | 当前连唱最小编号 |
| `board` | 长度 9，索引 1～8 为各法术公开石数量（含开局公开移除） |
| `deck_count` | 未使用牌堆数量 |
| `secret_slots` | 尚可选择的秘密石索引，0～3；没有内容 |
| `legal_actions` | 自己当前可执行的行动，旁观者为空 |
| `events` | 最近至多 100 条公开事件。`cast` 和 `miscast` 的 `hp_changes` 按座位顺序列出实际生命变化，回血为正，扣血为负。旧事件可能没有此字段 |
| `result` | 本轮原因、获胜座位、各座位本轮新增分数 |
| `winners` | 比赛结束后的胜者座位列表 |

参与者 `players[自己].hand` 在比赛中为 null，其他人的 hand 为法术编号数组；每轮 `round_end` 以及比赛 `finished` 后，真人参与者自己的 hand 也会返回（AI 席位仍保持普通观察视图，不返回自己的手牌）。`secrets` 仅自己可见。普通旁观者的所有 hand 和 secrets 都为 null；当房间所有座位都是内置 AI（`driver=builtin`）且请求者是旁观房主时，`players[].hand` 全部返回，方便观战，但 secrets 仍为 null。`secret_count` 和 `hand_count` 始终公开。sequence 和 last_transition 提供独立于显示日志的公开连续行动信息。seats 包含 driver 与 ai_version，但不返回内部 AI 记忆或权重。对局中的观察不包含完整牌堆、随机种子、其他人的秘密石或服务器内部状态。客户端可基于此前公开信息保留记忆。

## 行动

`POST /rooms/{code}/actions`：

```json
{"revision":6,"action":{"type":"cast","spell":3}}
```

可用 action：

```json
{"type":"cast","spell":1}
{"type":"stop"}
{"type":"take_secret","index":2}
{"type":"next_round"}
```

成功施放 4 号后，如果还有秘密石，进入 choose_secret，必须先完成 take_secret，再继续连唱或结束。只有成功施放过法术才允许 stop。NextRound 可由任意参赛者或旁观房主在 round_end 发出；普通旁观者的 legal_actions 为空。比赛 finished 后不再接受行动，另开房间开始下一场。

成功返回该调用者视角的最新房间状态。提交必须携带最新 revision；每次成功变更递增 1。HTTP 409 表示过时/重复提交，先重新观察再决定，不能直接盲重试。HTTP 400 是非法操作，401 是无效凭证，403 是权限不足，404 是房间/接口不存在，422 为字段或类型错误。错误体为 `{"error":"说明"}`。非法行动不会改变状态。

内置 AI 在后台自动行动，全 AI 房间只要含内置 AI 就会自动推进轮间；含真人的房间仍等待玩家推进轮间。外部 AI 断开时等待原凭证重连，不自动代打。
