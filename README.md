# LocalMark

只在本机运行的 Windows 10/11 x64 原生 Markdown 编辑器。使用 Rust 和 GPUI 0.3，在同一页面编辑与预览。光标所在的块显示带语法着色的 Markdown 原文，移到其他块后恢复排版。

**当前版本为 M1 编辑内核预览。** 可以在内存中编辑示例或指定的本地 UTF-8 文档。尚未实现保存和恢复，关闭窗口将丢失修改。请先用 Ctrl+A、Ctrl+C 复制需要保留的内容。

## 运行

在 Windows x64 上安装稳定版 Rust（MSVC 工具链）、Visual Studio 的 C++ 构建工具和含 fxc.exe 的 Windows SDK。在项目根目录运行以下命令。

~~~powershell
cargo run --locked -p localmark
cargo run --locked -p localmark -- .\docs\M0.md
~~~

首次编译需要下载依赖。缓存完整后可加入 `--offline` 构建。编辑器没有账号、遥测、在线更新或图片下载功能。GPUI 使用默认的 NullHttpClient。

## 试用

1. 单击标题，观察井号出现。再单击引用段落，标题会恢复排版。
2. 进入列表或围栏代码块，检查整块切到源码。原文的缩进和标记会保留。
3. 用中文输入法选词后按 Ctrl+Z，整次上屏应当一起撤销。Ctrl+Y 或 Ctrl+Shift+Z 重做。
4. 拖动选择文字，Ctrl+C 复制 Markdown 原文。Ctrl+V 仅接收纯文本。

M1 支持标题、段落、列表、引用、代码块、分隔线与基本行内格式。跨行强调等复杂结构可能保留标记。完整 GFM、图片落盘、文件管理和自动保存属于后续阶段。详见 [里程碑](docs/03-milestones.md) 和 [M0 验收记录](docs/M0.md)。

## 实现

- [编辑模型](core/src/editor.rs) 使用 Ropey 存放原文。所有编辑按 UTF-8 字节范围替换，输入法接口使用 UTF-16，撤销历史共享未改动的文本。
- [视图投影](core/src/view.rs) 用 comrak 解析块，维护渲染文本到源码的映射，结合内容哈希和序列匹配复用块 ID。
- [原生窗口](app/src/main.rs) 向后台线程发送最新文本快照，丢弃过期结果，等待期间保留上一版排版。[绘制层](app/src/surface.rs) 仅布局视口附近的行。
- [快捷键](app/src/keymap.rs) 统一注册编辑操作。运行时不依赖 WebView。

## 验证

~~~powershell
cargo fmt --all --check
cargo test --locked --workspace
cargo build --locked --workspace
cargo run --locked -p localmark -- --bench-frame 2> frame.log
~~~

本机 Windows x64 GNU 工具链验证中，19 项测试通过，包括 Unicode 随机编辑的字节回放、重复取消组字与撤销、换行后的点击映射、CRLF、字素边界、视图快照和活动块切换。CI 在 Windows MSVC 上检查格式、依赖树、单元测试和构建。

基准在 1,048,576 字节的混合 Markdown 样本上验证块切换，然后预热 5 帧，测量 30 次单字符提交。一次本地开发构建测得中位数 2.01 ms、P95 2.15 ms、最大 2.16 ms。范围为输入法提交回调至 GPUI 完成 CPU 绘制，每次计时后都验证当前输入已进入排版。未计入硬件输入、系统合成、屏幕扫描或异步解析。结果依赖文档结构及机器配置。

## 许可

本项目采用 [Apache-2.0](LICENSE)。输入处理参考 GPUI 0.3.0 的 examples/input.rs，原始版权及许可见 [LICENSE-GPUI](LICENSE-GPUI)。
