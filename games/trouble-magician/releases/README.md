# 出包魔法师 · 星塔之夜 v2.1.0

v2.1.0 的整局回放、白昼复盘和新版施法动画可通过 `main` 分支[本地运行](../README.md#本地运行)，也可以[自行打包](#从源码打包)。

## 下载 v2.0.1

[GitHub Release v2.0.1](https://github.com/orangebird806/one-seat-left/releases/tag/v2.0.1) 提供两个可离线玩的便携包。每个包都包含一个服务端、对应平台的启动器、游戏网页、四档内置 AI、白昼课堂、21 道课间题和玩法说明。

| 平台 | 下载与启动 |
| --- | --- |
| Windows x64 | [下载 ZIP](https://github.com/orangebird806/one-seat-left/releases/download/v2.0.1/trouble-magician-v2.0.1-windows-x86_64.zip)，解压后双击「仅本机启动.bat」。局域网开桌用「启动游戏.bat」 |
| Linux x86_64 | [下载 tar.gz](https://github.com/orangebird806/one-seat-left/releases/download/v2.0.1/trouble-magician-v2.0.1-linux-x86_64.tar.gz)，解压后在包内运行 `./start.sh` |

两个玩家包和三个资源包都在压缩包内附有 [MIT 许可](../LICENSE)，署名为 `Copyright (c) 2026 orangebird`。第三方许可单列在玩家包的 `THIRD_PARTY_NOTICES.txt` 中。版本信息和文件清单分别见 `VERSION.json`、`CHECKSUMS.json`。

## 从源码打包

在 `games/trouble-magician` 目录执行。需要 Python 3.10+、Node.js、npm、Rust 和目标平台的链接器。详情见[本地运行](../README.md#本地运行)。

```sh
# 第一次构建会校验或下载模型和插画
(cd web && npm ci && npm run build)

# Linux x86_64
cargo build --release --locked -p magician-server
python3 tools/package_release.py --platform linux
python3 tests/mentor_preview.py releases/v2.1.0/trouble-magician-v2.1.0-linux-x86_64.tar.gz

# Windows x64，使用 GNU 工具链
cargo build --release --locked -p magician-server --target x86_64-pc-windows-gnu
python tools/package_release.py --platform windows
python tests/mentor_preview.py releases/v2.1.0/trouble-magician-v2.1.0-windows-x86_64.zip
```

使用 MSVC 原生编译时，可传入 `--build-dir target/release`。打包脚本只从当前构建清单和固定的文件列表取材，不读取正在运行的房间。默认输出到 `releases/v2.1.0/`，拒绝覆盖同名文件，另存请加 `--output-dir`。包内有逐文件校验值，包外另有整个压缩包的 `.sha256`。解压测试也接受同目录中的 `SHA256SUMS.txt`。

## 复查旧标签

`v2.0` 的附件已由 v2.0.1 取代，`v2.1.0` 标签没有单独的发布附件。两个标签的模型和插画都与 v2.0.1 相同。要复查这两个标签，请先在 `main` 分支运行 `python3 tools/resources.py --all`，再切换到所需标签。保留下载的文件即可离线通过资源校验。

## 资源附件

玩家只需上表中的一个包。v2.1.0 的玩家包版本由游戏版本决定。模型和插画沿用[资源清单](../resources.lock.json)指定的 v2.0.1。以下命令可在本地重新打包并检查三个资源 ZIP。

```sh
python3 tools/resources.py --all
python3 tools/resources.py --all --check
python3 tools/resources.py --pack releases/resources-v2.0.1
python3 tests/release_resources.py releases/resources-v2.0.1
```

资源 ZIP 固定文件顺序、权限和时间戳。压缩库不同可能产生不同的压缩字节，命令会检查结果与清单一致。要发布变更过的资源时，先更新清单中的资源版本、附件名和文件列表，再用 `--pack 新目录 --update-lock` 重新固定校验值。不要覆盖已发布版本的资源。

独立对弈评测另用 `tools/package_mentor_preview.py --platform linux --with-tools` 生成开发包。它需要先构建整个 Rust 工作区。历史训练晋升记录与游戏版本分别维护。
