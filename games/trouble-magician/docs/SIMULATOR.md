# 快速规则模拟器

Rust 的 `magician-engine` 同时被网页服务端和离线模拟器直接链接，避免两份规则逐渐不一致。手牌为固定长度的编号计数数组；行动校验不分配合法行动列表；模拟可关闭日志；洗牌使用可复现的 SplitMix64 与拒绝采样，状态自带随机数生成器状态。先保持结构简单，暂不做 SIMD、并行搜索、GPU、复杂内存池或 Python 扩展。

## 编译与协议

```sh
cargo build --release --locked -p magician-simulator
./target/release/magician-simulator
```

Windows GNU 的路径为 `target/x86_64-pc-windows-gnu/release/magician-simulator.exe`。一行输入一个 JSON，一行输出一个 JSON，持续运行，逐行 flush，适合 Python 等研究程序启动一个长期子进程调用，避免每步启动进程。

依次输入：

```jsonl
{"op":"reset","players":4,"seed":12345,"first":0}
{"op":"observe","seat":0}
{"op":"legal","seat":0}
{"op":"step","seat":0,"action":{"type":"cast","spell":3}}
{"op":"snapshot"}
```

- `reset`：新比赛，显式种子，可选 first，默认 0；返回 ok。
- `observe`：与网页完全一致的有限信息观察；seat 为 null 时公共旁观视角。
- `legal`：指定座位可执行的动作。
- `step`：使用与 HTTP 相同的 action；返回 ok、phase、turn、round、winners。非法行动返回 error，状态不变。
- `snapshot`：返回包括手牌、牌堆、秘密石和 RNG 在内的完整状态。
- `restore`：输入 `{"op":"restore","state":<snapshot 返回值>}`。只接受自己保存的同版本可信快照；此离线研究功能不是面对不可信输入的服务器接口。

快照可以用来复盘和分叉搜索，但不能交给公平对局的策略作为 observation。网页服务器没有 snapshot/restore 端点。JSONL 模式默认关闭事件记录（可从自有快照中显式设置 record_events）；研究程序若需要完整公开事件历史，应启用它并每步保存输出的观察。高吞吐训练建议直接使用 Rust crate，绕开 JSON 编解码和进程通信。

Rust API：`Game::new(players, seed, first)`、`game.observe(Some(seat))`、`game.legal_actions(seat)`、`game.step(seat, action)`、`game.clone()`。对局的每个 cast / stop / take_secret / next_round 均为独立 step。可把 `record_events` 设置为 false 并清空 events 关闭日志，运行前后状态应在一致的日志设置下比较。

## 性能测量

```sh
cargo run --release --locked -p magician-simulator -- bench 10000
```

输出比赛数、step 数、秒数、每秒局数与 step 数和校验和。基准使用固定的编号轮转、第一次成功后收手、选择第一块秘密石的**测试脚本**，不属于产品 AI，也不用于评估策略。这里只衡量规则核心（5 人完整比赛，含重新洗牌和结算），不含 HTTP、持久化或 JSONL 往返。不同电脑结果不可直接当作同一基准。

`tests/integration.py` 验证模拟器 JSONL 的 reset、step、observe 和快照恢复；核心单元测试另外覆盖石头守恒、可见性、连唱合法性、D3 反噬、秘密石、两人伤害、群体结算和种子复现。

## 首次实测（2026-11-07）

Windows，Intel Core i7-12700H，Rust 1.94.0 GNU，release，单线程；命令 `magician-simulator bench 1000000`：

| 项目 | 实测 |
|---|---:|
| 完整比赛 | 1,000,000 |
| 行动步数 | 126,559,217 |
| 时间 | 3.369 秒 |
| 每秒完整比赛 | 296,848 |
| 每秒行动 | 37,568,869 |
| 校验和 | 28,199,345 |

这是上述固定测试脚本的本机规则核心吞吐量，不代表复杂 AI 决策、JSONL 或联网速度。
