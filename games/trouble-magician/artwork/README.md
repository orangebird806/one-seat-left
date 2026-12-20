# 星塔角色与场景

五张头像和三张场景收在 [v2.0 插画包](https://github.com/orangebird806/one-seat-left/releases/download/v2.0/trouble-magician-v2.0-art.zip) 中。运行 `python3 tools/resources.py` 后，原图会放到 `web/src/art/`。姓名、台词和角色介绍见 [cast.ts](../web/src/cast.ts)。

| 角色 | 文件 |
| --- | --- |
| 简单 · 露米 | `apprentice.webp` |
| 标准 · 罗岑 | `scholar.webp` |
| 困难 · 伊翁 | `elder.webp` |
| 血月 · 弦钥 | `blood.webp` |
| 导师 · 弦钥 | `guide.webp` |

## 哪些特征要保留

- **露米**是 18 岁的见习法师。橙发在一侧编成绳结，里面藏着一只小墨水杯。墨点落在脸颊，肩上的绳结与发辫呼应。
- **罗岑**是 35 岁的绘图师。深蓝发里有一道水色亮线，三角测绘镜偏在一侧，领口别着用地图折的燕子。
- **伊翁**的白发自然后梳，眉尖和两边的卷髭朝外挑。梅紫袍子配橄榄色棋盘衣领，别一枚小金塔。
- **弦钥**的两套造型都保留银色卷发、尖耳、红色细瞳、眼下小红滴和带两道牙印的月蚀发夹。夜里露出耳后的小翼，逆光下只笑一点点。白天把头发编到一边，换浅绿便装，露出小尖牙。两套都不戴眼镜，不加学院制服或夸张头饰。缩成小头像时先看轮廓和眼神。

## 同一座星塔的三种光线

| 场景 | 插画 | 何时出现 |
| --- | --- | --- |
| 星塔之夜 | `observatory-stars.webp` | 首页和普通对局。蓝紫色的暮光里有一颗金色流星，弧形石窗、铜望远镜和桌边的灯与白昼相呼应 |
| 白昼课堂 | `observatory-day.webp` | 学习模式，包括全血月练习桌 |
| 血月之夜 | `observatory-night.webp` | 非学习模式，至少有一名 AI 且所有 AI 都选血月。网页另叠加血月、雾和施法效果 |


## 怎么比较相似度

按角色类型查阅公开角色页和剧照，重点对照头像能看见的发型轮廓、面部记号、发饰、衣领以及它们的相对位置。

| 造型 | 查阅的公开图例 | 这次重点区分的地方 |
|---|---|---|
| 学徒 | [《小魔女学园》角色页](https://littlewitchacademia.jp/sp/character/) | 用橙色绳结发辫和倾倒的墨水杯辨认露米 |
| 学院讲师 | [《魔法使的约定》人物](https://sh-anime.shochiku.co.jp/mahoyaku-anime/chara/index.html) | 罗岑的单边测绘镜、白纸燕和金色等高线形成一组 |
| 老法师 | [《葬送的芙莉莲》勒鲁嫩剧照](https://times.abema.tv/articles/-/10117354)、[《物理魔法使马修》人物](https://mashle.pw/character/?chara=wirth) | 白发白须很常见，伊翁的识别点在卷髭、棋盘和塔形棋子 |
| 夜装 | [《邻家索菲》角色](https://kyuketsukisan-anime.com/character/)、[蕾米莉亚](https://danmaku.jp/archive/character/c007/)、[贞德](https://vanitas-anime.com/character/?id=jeanne) | 银发红眼本身容易撞，保留眼下红滴、耳翼、双缺口发夹和极简的黑红衣领 |
| 日装 | [《魔女之旅》人物与主视觉](https://majotabi.jp/) | 沿用夜装面部细节，以单侧细辫、蛋黄色小结和浅绿衣袖改变气质 |

这轮对照没有发现与上述图例在关键特征组合上明显雷同的造型。检索范围有限，不能保证与所有现有形象都不同。

## 生成记录

使用内置图像生成工具。每张图的完整提示词与引用的本项目参考图列在 [prompts.json](prompts.json) 的对应键和 `reference_inputs` 中。夜装参照露米确定头像比例，日装以夜装为底图。伊翁从原来的发髻版修订。提示词里的 PNG 文件名记录了创作时的参考图。原尺寸图片和早期试稿另行存档。上表链接只用于人工对照，游戏不加载第三方角色图，也没有用它们作为生图输入。
