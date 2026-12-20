AI 引擎

创建房间时选择「内置 AI」即可使用全部难度。服务端内置了策略和模型，不需要单独启动机器人。
网页首页的快速开局会搭配简单、标准和困难。也可以直接选择「血月挑战」或「学习模式」。

简单    apprentice-v2，命中一次就停，仅在剩 1 血时避开上次猜错的法术。
标准    按人数取最接近简单与困难 Elo 中点的版本。
困难    r3，沿用上一版专家。四人局约 2096 Elo。
血月    expectimax-v4，弦钥在白昼课堂也会用这套本领帮你读牌。

bots.json 列出了人数与实际版本的对应关系。已开局的房间继续使用保存的版本。
magician-ai.exe 可用来离线评测或作为外部客户端的决策引擎。
在 bots 目录跑四人评测可以用以下命令。

  magician-ai.exe arena easy,normal,hard,expert 40 0 12345
  magician-ai.exe arena expert,r3,r3,r3 40 0 12345

r3 会按人数调用上一版专家。本地接口见 docs/API.md。
