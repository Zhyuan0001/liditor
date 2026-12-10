# editor-lite 开发笔记

## 这是什么

Rust + [Rune](https://github.com/anomalyco/rune) 写的轻量原生编辑器，定位在记事本和 IDE 之间。
公开仓库 <https://github.com/Zhyuan0001/editor-lite>。设计取舍见仓库里的 `README.md`，
不再重复。

## 现状（2026-12-10）

- 远端 `main` 是 0.2.3：`src/main.rs` 单文件 5,156 行，13 条冒烟用例。
- 本地分支 `refactor/modules` 领先远端，内容有三块：
  1. 把 `main.rs` 按主题拆成 `app` `config` `fs` `keys` `lsp` `menu` `search` `session` `ui` `vim`
     十个模块，`main.rs` 只剩模块声明和入口。
  2. 写测试时查出的缺陷修复，共 6 处，见下一节。
  3. 冒烟用例从 13 条增加到 26 条。
- 这些改动**还没有推送到 GitHub**。本地 git 没有远端凭据，推送要用 GitHub 连接器按文件内容提交。

## 0.2.4：语言服务按语言分开

改之前的限制：整个窗口只有一个语言服务器，按 pyright → clangd → matlab 的顺序找第一个能启动的，
启动了全用它。装了 pyright 时打开 `.c` 文件，clangd 根本不会启动。

现在的做法（`src/lsp.rs`）：

- `LANGS` 一张表，每行一种语言：语言名、LSP 的 `languageId`、扩展名、候选服务器（按优先级）。
  加一种语言就是加一行。
- 打开某种语言的第一个文件时才启动它的服务器；`lsp_tried` 记住启动失败过的语言，不会每帧重试。
- 服务器怎么找，依次是：`EDITOR_LSP`（调试用，覆盖所有语言）、`config.toml` 的 `[lsp]` 条目
  （键可以是语言名或扩展名，值是 `off` 或命令行），最后才是表里的候选。
- 命令行原样传给服务器，所以 `c = "clangd --compile-commands-dir=build"` 这种大型工程用法可行。
- `resolve()` 会在 `PATH`、`~/lsp/node_modules/.bin`、`~/.local/bin` 里找，并且找 `.exe` / `.cmd` / `.bat`；
  `.cmd` / `.bat` 通过 `cmd /c` 启动（Windows 上 npm 装的服务器是这种壳）。
- `initialize` 现在把打开的文件夹作为 workspace 报给服务器（`rootPath` + `workspaceFolders`），
  clangd 和 rust-analyzer 因此会自己索引整个工程。
- 服务器反向发来的请求（`workspace/configuration`、进度令牌、能力注册）现在会得到回应，以前是被丢掉，
  有的服务器会因此一直等。
- 命令面板多了 `server info` / 「语言服务状态」，在状态栏显示当前跑着哪些服务器。

已知的取舍：表里 `c` 和 `cpp` 是两行，一个同时有 `.c` 和 `.cpp` 的工程会起两个 clangd，
各自索引一遍。想省内存就在 `[lsp]` 里把不用的那行 `off` 掉。javascript/typescript 同理。

## 这轮修掉的缺陷

| 现象 | 原因 | 改动位置 |
| --- | --- | --- |
| `config.toml` 里写 `vim = true` 不生效 | 启动时读到了配置但没应用到状态 | `app.rs` 的 `init` |
| Vim 模式下在 `:` 命令行、查找框、快速打开里打字，字符同时被当成普通模式命令（`:%s/a/b/` 输到 `/` 焦点被抢走，路径里的 `dd` 删掉一行） | 没有区分“正在浮层里输入” | `app.rs` 新增 `typing_in_overlay`，`keys.rs` 加判断 |
| 光标在编辑框里时，`Alt+Left/Right`（后退/前进）和 `Alt+Up/Down`（移动行）都不触发 | Rune 编辑框自带的光标移动先处理了这些组合键（按“上一个词”“上一行”理解），不往下传 | `vim.rs` 的编辑框按键入口里优先处理这四个组合键 |
| `Ctrl+Space` 补全没有反应 | 空格键在事件里是字符 `" "`，快捷键匹配只认名字 `space` | `keys.rs` 的 `key_matches` |
| 向下移动一行后光标停在行中间 | 新行首位置算错了（用了不相干的两个长度相加） | `app.rs` 的 `move_current_line` |
| Windows 上配置、会话、备份文件的位置取决于程序从哪个目录启动 | 这三个路径都从 `HOME` 推算，而 Windows 默认没有 `HOME` | `config.rs` 新增 `home_dir`，没有 `HOME` 时用 `USERPROFILE` |

Windows 那一条是读代码得出的结论，没有在 Windows 上运行过，其余五条都有冒烟用例覆盖。

## 构建与测试

```bash
. ~/rune-env/env.sh                       # 每个新 shell 都要先执行，否则报 no GPU adapter
cd /home/user/Doubao/chats/38458445834855170/editor-lite
CARGO_TARGET_DIR=../rune/target cargo build        # 增量约 6 分半，冷启动约 16 分钟
python3 tests/smoke.py ../rune/target/debug/editor-lite            # 26 条，约 35 分钟
python3 tests/smoke.py ../rune/target/debug/editor-lite --fast     # 19 条不需要语言服务器的
python3 tests/smoke.py ../rune/target/debug/editor-lite --only=split
```

## 写冒烟用例时要知道的事

每一条都是这轮实际踩过的：

- **一次只跑一个编辑器进程。** 这台机器只有 2 核，两个带语言服务器的用例并行会超过脚本
  300 秒的超时，报成失败。
- **必须用调试版二进制。** 发布版的无界面导出（`--tree`）会卡住。
- **带语言服务器的用例每条约 3 分钟**，所以观察时间 `--at` 能小就小。
- **脚本里的按键名是键，不是快捷键名。** 空格要写 `" "`；`"space"` 会被拒绝。
- **脚本里的 Ctrl 快捷键要写 `cmd=True`。** 在 macOS 之外，Rune 把 Ctrl 同时报告为 Ctrl 和
  主修饰键，只设 `ctrl` 的事件会在文本输入那一层被拦下。
- **`type` 事件不会产生换行。** 字符串里的 `\n` 会被丢掉，换行要单独发 `Enter`。
- **括号和引号会被自动补全。** 想造出有语法错误的代码，用未定义的名字，不要用单个 `(` 或 `"`。
- **光标一动，状态栏提示就被清空。** 断言提示文字要放在移动光标之前的时间点。
- **观察时间要晚于最后一个事件。** 事件设在第 7 秒而观察在第 3 秒，什么都不会发生。

## 文件放在哪里

这台云主机只有 `/home/user` 是持久盘。本项目相关的都在持久盘上：

| 内容 | 路径 |
| --- | --- |
| 编辑器源码 | 本目录 |
| Rune 源码与构建产物 | 同级 `../rune`（`target/` 约 44 GB，可删除后重建） |
| Rust 工具链 | `~/.cargo`、`~/.rustup` |
| 软件渲染环境 | `~/rune-env` |

`/tmp` 下的探测脚本和日志都是一次性的，没有保留价值。

## 下一步

1. 把本地改动推送到 GitHub（直接推 `main` 还是先推分支，由仓库主人决定）。
2. 在 Windows 真机上按 `docs/windows-verification.md` 走一遍，尤其是语言服务器能否启动。
3. Vim 的括号类文本对象：光标在括号前时，还不会像真正的 Vim 那样跳到行内下一对括号。
