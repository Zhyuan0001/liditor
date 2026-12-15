# Rune 补丁（固定 rev `f118ed6f0aa1920ee2f3f773f9ad4f600658bff9`）

Liditor 以路径依赖使用同级 `../rune` 检出。对 Rune 的最小改动集中在本目录，作为 `git apply`
可用的补丁保存，由 `scripts/apply-rune-patches.sh` 应用到 `../rune`（本地与 CI 相同），不依赖
手工修改。升级 Rune rev 时若补丁上下文不再匹配，脚本会明确报错而不是静默跳过。

| 补丁 | 作用 |
|---|---|
| `0001-code-editor-original-line-numbers.patch` | `rune-kit::CodeEditor` 的 gutter 在存在显示变换（折叠/替换）时，用 `TextEdit::model_index` 把每个可见显示行映射回原始模型行号，保持折叠后的行号与文档一致；gutter 宽度按最大行号计算。 |

同步应用：

```sh
bash scripts/setup-rune.sh        # 检出固定 rev 并应用本目录补丁
bash scripts/apply-rune-patches.sh ../rune
```
