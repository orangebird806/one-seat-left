# 就差你了 · One Seat Left

一个人来，也能坐满一桌。

两款桌游都可以和朋友联机，也可以让内置 AI 补齐空位。每款游戏都有自己的启动程序、依赖锁文件、模型和测试，可以同时运行。

| 游戏 | 人数 | 内置 AI | 默认地址 |
| --- | --- | --- | --- |
| [CaboGame](games/cabo/README.md) | 2～4 人 | Easy、Normal、Hard | [localhost:8080](http://localhost:8080/) |
| [出包魔法师 · 星塔之夜](games/trouble-magician/README.md) | 2～5 人 | 简单、标准、困难、血月，另有[白昼课堂](games/trouble-magician/docs/MENTOR.md) | [127.0.0.1:3000](http://127.0.0.1:3000/) |

## 出包魔法师 v2.1.0 · 源码版

在 `main` 分支[从源码启动](#从源码启动)，就能看到法术从施法者飞向目标，念空时反噬自己。打完一局后，点「白昼复盘」就能切换座位、逐手重看，也可以导出回放，在大厅重新导入。回放能还原全桌手牌和秘密石，分享前请留意。

## 出包魔法师 v2.0.1 · 可下载的玩家包

[Windows x64](https://github.com/orangebird806/one-seat-left/releases/download/v2.0.1/trouble-magician-v2.0.1-windows-x86_64.zip) · [Linux x86_64](https://github.com/orangebird806/one-seat-left/releases/download/v2.0.1/trouble-magician-v2.0.1-linux-x86_64.tar.gz) · [全部附件与版本说明](https://github.com/orangebird806/one-seat-left/releases/tag/v2.0.1)

下载对应系统的玩家包，解压整个文件夹。Windows 双击「仅本机启动.bat」，Linux 在解压后的目录运行 `./start.sh`。四档 AI、导师、课间题和场景插画都已打包，可以离线玩。局域网联机和升级方法见[游戏说明](games/trouble-magician/README.md#玩家包)。整局回放和新版施法动画需要 v2.1.0。

## 从源码启动

两款游戏都需要 Rust 和 Cargo。出包魔法师还需要 Node.js 22.12+ 或 24、npm 和 Python 3.10+。首次构建出包魔法师时会自动获取 v2.0.1 的模型与插画，并校验 SHA-256。如需离线构建，请看[资源说明](games/trouble-magician/README.md#源码资源)。

**CaboGame** 在 Windows 上双击 [start.cmd](games/cabo/start.cmd)。Linux 和 macOS 在仓库根目录运行

```sh
cd games/cabo
./start.sh
```

**出包魔法师** 在 Windows 上进入 `games/trouble-magician`，用 PowerShell 运行 `.\start.ps1`。Linux 和 macOS 在仓库根目录另开终端运行

```sh
cd games/trouble-magician
(cd web && npm ci && npm run build)
cargo run --release --locked -p magician-server
```

## 目录约定

- 每款游戏放在 `games/<游戏名>/` 下。构建、测试和打包命令均在对应游戏目录运行。
- CaboGame 从 [models/](games/cabo/models/README.md) 加载 Hard 模型。出包魔法师在编译时嵌入 AI 模型，仓库只保留[资源清单](games/trouble-magician/resources.lock.json)、难度配置与评测记录。
- 房间存档、训练数据、编译缓存和本地发布包留在各自的游戏目录中，由 Git 忽略。

## 许可

© 2026 orangebird

One Seat Left 采用 [MIT 许可](LICENSE)。两款游戏各自附有许可正文，见 [CaboGame](games/cabo/LICENSE) 和 [出包魔法师](games/trouble-magician/LICENSE)。第三方组件保留各自的许可，详见 [CaboGame 第三方声明](games/cabo/THIRD_PARTY_NOTICES.md) 和 [出包魔法师说明](games/trouble-magician/README.md#许可)。
