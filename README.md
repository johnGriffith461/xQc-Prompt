# xQc 提示词助手

在 Windows 上，写好一句需求，按 **Ctrl + Shift + X**，让你选的模型把它改写成一段可以直接发给 Codex 的提示词。默认自动写回输入框，发送由你决定。

**[下载 Windows x64 版](https://github.com/johnGriffith461/xQc-Prompt/releases/latest/download/xQcPrompt-Windows-x64.zip)** · [版本与校验值](https://github.com/johnGriffith461/xQc-Prompt/releases/latest) · [MIT 许可证](LICENSE)

![xQc 提示词助手的改写风格设置](assets/styles.png)

## 第一次使用

1. 解压下载的 ZIP，运行 `xQcPrompt.exe`。
2. 在「模型连接」选择 OpenAI 兼容或 Anthropic，填写接口地址、API Key 和模型名称。也可以从服务商拉取模型列表。支持免密的本地接口时，密钥可以留空。
3. 点击「测试连接」，成功后保存。回到 Codex，把光标放在草稿输入框内，点星芒按钮或按 **Ctrl + Shift + X**。改写中再点一次可以取消。
4. 右键星芒按钮切换风格。要先看结果，在「高级设置」里把写回策略改为「预览确认」。也可以选「仅复制结果」。

## 选择风格

| 风格 | 适合的需求 |
| --- | --- |
| xQc 压榨指令 | 催进度、追问原因、边描述边补充约束 |
| xQc 狂暴压榨 | 强烈吐槽、即兴反问、中英混合口述 |
| Steady 稳健润色 | 把草稿整理成清晰的任务说明 |
| 工程规格 | 按目标、范围、约束和验收标准整理复杂任务 |

每档都能编辑提示词。内置 xQc 档在本地识别场景，并检查数字、指定文案和部分限制用语。模型把简短催促改成客套话时，程序可能用本地口语开场接回原稿。两档内置 xQc 风格遇到几乎照抄原文的结果时，会在剩余超时时间内额外请求一次模型，可能产生额外用量。若仍过于相似，保留原稿。自定义提示词会接管该档改写。具体结果因模型而异，发送前请核对。

## 操作与数据

- 在「外观」选择跟随系统、浅色或深色，设置按钮展开方式和流式预览。流式预览只显示生成中的文字，写回策略单独设置。
- 在「快捷操作」更换快捷键、关闭跟随或设置允许的进程。默认允许 `Codex.exe` 和 `ChatGPT.exe`。快捷键冲突可改为 **Ctrl + Shift + F9**。
- 助手通过 Windows 剪贴板读取当前输入框的整段草稿，发送给你配置的模型服务。写回前会核对窗口和草稿。切换窗口或改动原文可能导致写回暂停，可右键复制上次结果。
- 配置文件位于 `%LOCALAPPDATA%\xQcPrompt\config.json`，包含明文 API Key。日志在同目录的 `rust.log`。请勿公开配置文件。模型服务的费用和数据处理规则由服务商决定。

## 从源码构建

使用 Windows x64、Rust stable MSVC 工具链、Visual Studio C++ 生成工具和 Windows SDK。首次构建需要联网获取 Cargo.lock 锁定的依赖。

```powershell
git clone https://github.com/johnGriffith461/xQc-Prompt.git
cd xQc-Prompt
cargo build --release --locked
cargo test --release --locked
.\target\release\xqc-prompt.exe --settings
```

桌面回归工具使用 Python 3 标准库。可执行文件来自上一步构建，测试使用隐藏桌面和临时配置。

```powershell
python tools/hidden_smoke.py all
python tools/perf_probe.py
```

[提示词](src/prompts.rs) · [场景识别与校验](src/voice.rs) · [模型请求](src/llm.rs) · [界面](src/ui) · [Windows 集成](src/win.rs)

本项目是社区工具，与 xQc 和 OpenAI 均无官方关联。项目代码采用 MIT 许可证，发行包中的第三方组件适用各自的许可证。
