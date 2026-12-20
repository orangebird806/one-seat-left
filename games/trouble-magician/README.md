# 出包魔法师 · 星塔之夜 v2.1.0

2～5 人的网页桌游。你能看见桌上每个人的魔法石，唯独看不见自己的。可以和朋友联机、挑战血月，或在白昼课堂里与导师弦钥拆解同一手牌。手机和电脑都能玩。

**v2.1.0 源码版** 支持整局回放、白昼复盘和新版施法动画。请在 `main` 分支按[本地运行](#本地运行)的步骤启动。下文的开发命令都在合集的 `games/trouble-magician` 目录中运行。

也可以直接下载 [v2.0.1 玩家包](#玩家包)，离线体验四档 AI 和白昼课堂。

## 已实现

- 创建房间、六位房间码与邀请链接、真人多人对战、刷新恢复当前座位。
- 0～5 个 AI 席位；内置 AI 自动就位，也可切换外部客户端。每席独立选择简单、标准、困难或血月，允许房主旁观全 AI 比赛。
- 权威服务端规则；客户端仅收到对应座位可见的信息。普通对局的旁观房主看不到任何手牌与秘密石；全内置 AI 对局的观战者可以看到所有 AI 手牌。每轮结束和游戏结束后，玩家可以看到自己的手牌。
- 8 种法术、递增连唱、D3 骰子、猫头鹰秘密石选择、牌堆耗尽、每轮结算、8 分及同分判定。
- 房间文件保存与重启恢复，修订号防止重复/过时行动；每秒轮询同步。
- 首页「✦ 和 AI 开一局」快速创建 1 名真人 + 3 名内置 AI 的对局；玩家便携包解压双击即可运行。
- 共用 Rust 规则核心；离线 JSONL 模拟器、确定性种子、状态复制/恢复和性能基准。

## 先玩一局

咏唱时，法术从施法者的头像飞向目标，念空会反噬自己。爱心随命中变化。看「咏唱记录」可以按顺序回顾其他人念了什么，红色 × 表示念空。

从 v2.1.0 起，新开的对局支持整局回放。普通、血月和学习桌打到终局后，点「白昼复盘」逐手看，或点「导出回放」保存。下次在大厅点「导入回放」，选 `*.replay.json` 就能继续看。分享前请留意，收到文件的人可以查看全桌的牌。旧版已开局的房间仍能继续玩，缺少完整记录时无法导出整局。

- 「和 AI 开一局」在流星划过的星塔上开桌，由简单、标准和困难各一位陪你打四人局。自建房可混搭，取消房主参与即可旁观。
- 「血月挑战」让你迎战三位弦钥。其他对局只要有电脑，且全部电脑选血月，桌面也会变成红黑夜景。
- 「学习模式」固定为白天，最多一位真人。导师用本席能看到的信息推演。收起提示，自己先猜一手，然后翻笔记、选另一招、换个条件试试。全内置 AI 练习桌可以单步演示。
- 「试走」可以挑骰点、翻秘密石、沿着一串咒语往下算。真走到下一声后如果建议变了，还能对照上页的打算。每轮结束可翻开「课后小笺」重选，点「翻牌对答案」核对弦钥猜过的手牌。
- 「弦钥的课间题」有 21 道题。可以选「按实战选招」收起题目提示，自己从全部合法行动里挑。也能在实战笔记或复盘里点「留下这一手」，存自己的题。玩法见[白昼课堂](docs/MENTOR.md)。

简单只在 1 血时避开自己上次猜错的法术，成功一次或换轮就会忘记。困难沿用上一版专家 `r3`，四人局约 2096 Elo。标准取简单与困难 Elo 的中点附近，四人局目标 1548，实测约 1546。血月对应 `expert`，桌边导师使用同一版 `expectimax-v4`。四档都在本地运行，已有存档保留原来的策略。

## 玩家包

下面的下载均为 **v2.0.1**。要体验整局回放和新版施法动画，请[从源码运行 v2.1.0](#本地运行)。

[Windows x64](https://github.com/orangebird806/one-seat-left/releases/download/v2.0.1/trouble-magician-v2.0.1-windows-x86_64.zip) · [Linux x86_64](https://github.com/orangebird806/one-seat-left/releases/download/v2.0.1/trouble-magician-v2.0.1-linux-x86_64.tar.gz) · [全部附件与版本说明](https://github.com/orangebird806/one-seat-left/releases/tag/v2.0.1)

- **Windows x64** 解压整个目录。自己玩双击「仅本机启动.bat」。要和局域网里的朋友玩，双击「启动游戏.bat」，把窗口里显示的地址发给朋友。
- **Linux x86_64** 需要 glibc 2.34 或更高版本。解压后在包内执行 `./start.sh`，访问 [127.0.0.1:3000](http://127.0.0.1:3000/)。局域网开桌可用 `BIND_ADDR=0.0.0.0:3000 ./start.sh`，朋友通过房主的局域网地址加入。
- **更新与备份** 关闭旧服务，将新包解压到另一个文件夹，再把原来的 `data/` 复制过去。个人课间题保留在原浏览器和站点中。
- **校验** 两个玩家包各约 12 MB，自带四档 AI 和导师。可以用 [SHA256SUMS.txt](https://github.com/orangebird806/one-seat-left/releases/download/v2.0.1/SHA256SUMS.txt) 核对下载文件。包内的 `VERSION.json` 和 `CHECKSUMS.json` 记录版本及各文件的校验值。

## 源码资源

v2.1.0 沿用 v2.0.1 的模型和插画。[资源清单](resources.lock.json) 固定版本、文件名、大小和 SHA-256。`npm run build` 或 `npm run dev` 会自动获取缺少的运行资源。文件完整时只做本地校验。直接运行 Cargo 前，请先执行 `python3 tools/resources.py`。运行测试还需要 `--all`。

| 附件 | 内容 | 用途 |
| --- | --- | --- |
| [models.zip](https://github.com/orangebird806/one-seat-left/releases/download/v2.0.1/trouble-magician-v2.0.1-models.zip) | 15 份模型 | 编译游戏服务端 |
| [art.zip](https://github.com/orangebird806/one-seat-left/releases/download/v2.0.1/trouble-magician-v2.0.1-art.zip) | 5 张头像、3 张场景 | 构建网页 |
| [test-models.zip](https://github.com/orangebird806/one-seat-left/releases/download/v2.0.1/trouble-magician-v2.0.1-test-models.zip) | 6 份历史模型 | 回归测试和评测 |

离线安装时，把所需 ZIP 原名放到同一个目录，运行 `python3 tools/resources.py --from-dir /path/to/downloads`。可加 `--all` 安装测试模型。资源有本地修改时脚本会停止，备份后可以用 `--repair` 恢复发布版。只想核对文件可用 `--check`。构建与验证玩家包见[发布说明](releases/README.md)。

## 本地运行

需要 Node.js 22.12+ 或 24、npm、Python 3.10+ 和 Rust 1.94+。在 `games/trouble-magician` 中执行

```sh
cd web
npm ci
npm run build
cd ..
cargo run --release --locked -p magician-server
```

打开 http://127.0.0.1:3000 。Windows 可使用 `./start.ps1`。

Windows MSVC Rust 需要 Visual Studio C++ Build Tools。若已经有 MinGW GCC，可执行 `rustup toolchain install 1.94.0-x86_64-pc-windows-gnu --profile minimal`，再运行 `./start.ps1 -Gnu`。需要完整 GNU 工具链（仅添加 target 仍会用 MSVC 编译构建脚本）；GCC 须在 PATH 中。

开发时完成资源准备后启动 Rust 服务，再在 `web` 运行 `npm run dev`，前端 http://127.0.0.1:5173 会把 `/api` 转发给后端。

两个人可用不同浏览器或不同标签页加入同一房间。座位凭证保存在当前标签页的 sessionStorage，刷新不会丢失；关闭标签页会丢失座位凭证，请保持标签页打开。按钮“返回大厅”保留当前房间，可通过“我的房间”返回。真人掉线不会自动代打，内置 AI 则在服务端持续运行。

## 部署到个人网站

这是带服务端的游戏，需要可运行 Rust 程序或 Docker 的主机，不能仅放在 GitHub Pages 等纯静态托管。

```sh
docker compose up -d --build
```

推荐使用子域名，例如 `magic.example.com`。Caddy 配置：

```caddy
magic.example.com {
    reverse_proxy 127.0.0.1:3000
}
```

DNS 指向主机后，Caddy 会处理 HTTPS。Compose 的服务端口默认仅开放给本机反向代理；数据保存在 `magician-data` 卷。非 Docker 部署可使用 systemd 托管构建后的 `magician-server`，同时复制 `web/dist`。

| 环境变量 | 默认值 | 用途 |
|---|---|---|
| `BIND_ADDR` | `127.0.0.1:3000` | 服务监听地址；内网联机可设为 `0.0.0.0:3000` |
| `DATA_DIR` | `data` | 房间存档目录，需可写且仅服务管理员可读 |
| `WEB_DIR` | `web/dist` | 前端构建目录 |
| `EXPERT_MODEL`、`EXPERT_MODEL_2` 至 `EXPERT_MODEL_5` | 未设置 | 如需复现实验，可显式指定旧式残差网络 JSON 文件。按人数的设置优先。使用第四轮专家时请留空环境配置，不要传空字符串 |

当前使用单进程、全局串行提交和文件快照，适合个人网站的小规模对局。不要让多个服务实例共用同一存档目录。公开站点可在反向代理上限制请求频率。服务器管理员和拿到 AI 凭证的房主具有受信任权限；普通玩家接口不会泄露隐藏信息。创建房间时会清理超过 30 天的旧房间，最多保留 1000 个。没有账号系统、聊天、踢人或掉线托管。

界面使用本机字体和包内插画。游戏和导师推演无需外部服务。

## AI 接口与模拟器

- [弦钥的夜课笔记，含两手实战的推演和试验结果](docs/MENTOR-NIGHT.md)
- [导师的推演方法、案例与复现步骤](docs/MENTOR-DEVELOPMENT.md)
- [难度校准与第四轮策略开发记录](docs/AI-ROUND4.md)
- [人物设定、游戏插画与相似性检查](artwork/README.md)
- [低写盘训练、重放和复核](training/round4/README.md)
- [第三轮双人专家的历史评测](docs/AI-NN-ROUND3.md)
- [NN 第二轮：多人专家的晋升记录](docs/AI-NN-ROUND2.md)
- [启发式专家的历史评测](docs/AI-ROUND2.md)
- [神经网络与强化学习首轮训练](docs/AI-NN-ROUND1.md)
- [AI 版本历史和后续 NN 路线](docs/AI.md)
- [HTTP 房间/AI 协议](docs/API.md)
- [模拟器和性能测量](docs/SIMULATOR.md)
- [规则约定及出处](docs/RULES.md)
- [验证记录与复查命令](docs/VERIFICATION.md)

内置 AI 开局后自动行动，记忆随房间保存；计算在后台执行，不占用房间操作锁。外部模式中，房主点击“查看 AI 接口凭证”后把独立 token 交给客户端，并由客户端调用 ready。策略版本和低难度中间版本均被保留，详见 AI 文档。

命令行也支持 `easy`、`normal`、`hard`、`expert`。例如，构建后运行 `target/release/magician-ai arena expert,r3,r3,r3 40 0 12345`，即可观察四人专家与三名上一代专家的同桌表现。40 局适合检查程序是否运转正常。

## 检查

```sh
python3 tools/resources.py --all
(cd web && npm ci && npm run build)
cargo test --workspace --release --locked
cargo build --release --workspace --locked
cargo build --release --locked -p magician-ai --example lesson_view --example lesson_cases
python3 tools/build_lessons.py --check
python3 tests/integration.py
python3 tests/round4_rooms.py
python3 tests/learning.py
python3 tests/replays.py
```

GNU Windows 构建时使用 `cargo +1.94.0-x86_64-pc-windows-gnu test --workspace --locked --target x86_64-pc-windows-gnu`，build 命令同理。集成测试使用临时数据目录与临时端口，覆盖真人对战、完整比赛、AI 席位和难度确认、权限、版本冲突、隐藏信息、服务重启和模拟器协议。

用 Chrome 和 `playwright-core` 运行 `node tests/replay_ui.cjs`，可以检查赛后复盘、导入导出、座位动效及不同屏宽下的显示。`CHROME` 可指定浏览器路径。

## 许可

© 2026 orangebird

本项目的源码、文档、随附模型和原创插画采用 [MIT 许可](LICENSE)。玩家包与资源包均附有许可正文，也可点击游戏页脚的「© 2026 orangebird · MIT」离线查看。

本项目为非官方同人实现，未使用官方图片。游戏名称和原作归其原权利人所有。第三方依赖保留各自的许可，相关声明见玩家包中的 `THIRD_PARTY_NOTICES.txt`，版本见 [Cargo.lock](Cargo.lock) 和 [web/package-lock.json](web/package-lock.json)。
